use core::time::Duration;
use kinet2d::{Collider, Contact, Entity, Error, Filter, FixedClock, Normal, Vec2, World};
use std::collections::BTreeMap;

fn square(half: i32) -> Collider {
    Collider::new(Vec2::from_raw(half, half)).unwrap()
}

#[test]
fn limits_and_reuse_preserve_other_bodies() {
    assert!(matches!(
        World::<()>::with_capacity(2, 3),
        Err(Error::InvalidLimits)
    ));
    let mut empty = World::with_capacity(0, 0).unwrap();
    assert_eq!(
        empty.spawn(Vec2::ZERO, Vec2::ZERO, ()),
        Err(Error::EntityLimit)
    );
    assert_eq!(empty.reserved_bytes(), 0);

    let mut world = World::with_capacity(3, 2).unwrap();
    let mut spawn = |label| world.spawn(Vec2::ZERO, Vec2::ZERO, label).unwrap();
    let first = spawn("first");
    let middle = spawn("middle");
    let last = spawn("last");
    let reserved = world.reserved_bytes();
    assert_eq!(
        world.spawn(Vec2::ZERO, Vec2::ZERO, "full"),
        Err(Error::EntityLimit)
    );
    world.set_collider(middle, square(2)).unwrap();
    world.set_collider(last, square(3)).unwrap();
    assert_eq!(
        world.set_collider(first, square(1)),
        Err(Error::ColliderLimit)
    );
    world.set_collider(last, square(4)).unwrap();
    assert_eq!(world.despawn(middle), Some("middle"));
    assert_eq!(world.despawn(middle), None);
    assert_eq!(
        world.set_collider(middle, square(1)),
        Err(Error::UnknownEntity)
    );
    assert_eq!(world.remove_collider(middle), Err(Error::UnknownEntity));
    assert!(world.body(middle).is_none());
    assert_eq!(world.body(last).unwrap().data, &"last");
    assert_eq!(world.collider(last), Some(square(4)));
    let new = world.spawn(Vec2::ZERO, Vec2::ZERO, "new").unwrap();
    assert_eq!(new.slot(), middle.slot());
    assert_ne!(new.generation(), middle.generation());
    assert!(world.body_mut(middle).is_none());
    assert_eq!(world.collider(new), None);
    world.set_collider(first, square(2)).unwrap();
    assert_eq!(world.remove_collider(last).unwrap(), Some(square(4)));
    assert_eq!(world.remove_collider(last).unwrap(), None);
    assert_eq!(world.collider(first), Some(square(2)));
    assert_eq!(world.collider_count(), 1);
    assert_eq!(world.len(), 3);
    assert_eq!(world.reserved_bytes(), reserved);
}

#[test]
fn user_systems_edit_dense_rows_and_motion_saturates() {
    let mut world = World::with_capacity(3, 0).unwrap();
    let a = world
        .spawn(Vec2::from_raw(i32::MAX, i32::MIN), Vec2::ZERO, 7)
        .unwrap();
    let b = world.spawn(Vec2::ZERO, Vec2::ZERO, 3).unwrap();
    for body in world.bodies_mut() {
        *body.velocity = Vec2::from_raw(*body.data, -*body.data);
        *body.data += 1;
    }
    world.step();
    assert_eq!(
        world.body(a).unwrap().position,
        Vec2::from_raw(i32::MAX, i32::MIN)
    );
    assert_eq!(world.body(b).unwrap().position, Vec2::from_raw(3, -3));
    assert_eq!(world.bodies().map(|b| *b.data).collect::<Vec<_>>(), [8, 4]);
    assert_eq!(Vec2::from_raw(128, -384).to_units(), (0.5, -1.5));
    assert_eq!(
        Vec2::from_units(i32::MAX, i32::MIN),
        Vec2::from_raw(i32::MAX, i32::MIN)
    );
}

#[test]
fn edge_touch_layers_depth_and_ties() {
    assert_eq!(
        Collider::new(Vec2::from_raw(1, 0)),
        Err(Error::InvalidHalfSize)
    );
    assert_eq!(
        Collider::new(Vec2::from_raw(-1, 1)),
        Err(Error::InvalidHalfSize)
    );
    let mut world = World::with_capacity(3, 2).unwrap();
    let a = world.spawn(Vec2::ZERO, Vec2::ZERO, 'a').unwrap();
    let b = world.spawn(Vec2::from_raw(-4, 0), Vec2::ZERO, 'b').unwrap();
    let other = world.spawn(Vec2::ZERO, Vec2::ZERO, 'c').unwrap();
    let red = Filter { group: 1, mask: 2 };
    let blue = Filter { group: 2, mask: 1 };
    world.set_collider(b, square(2).with_filter(blue)).unwrap();
    world.set_collider(a, square(2).with_filter(red)).unwrap();
    assert_eq!(world.visit_contacts(|_, _, _| panic!("touch")).contacts, 0);
    world.body_mut(b).unwrap().position.x += 1;
    let mut hits = Vec::new();
    let stats = world.visit_contacts(|c, left, right| {
        assert_eq!((*left, *right), ('a', 'b'));
        hits.push(c);
    });
    let hit = Contact {
        a,
        b,
        normal: Normal::NegX,
        depth: 1,
    };
    assert_eq!(stats.contacts, 1);
    assert_eq!(hits, [hit]);
    assert_eq!(
        hit.separated_position(a, Vec2::ZERO),
        Some(Vec2::from_raw(1, 0))
    );
    assert_eq!(
        hit.separated_position(b, Vec2::from_raw(-3, 0)),
        Some(Vec2::from_raw(-4, 0))
    );
    assert_eq!(hit.separated_position(other, Vec2::ZERO), None);
    world
        .set_collider(b, square(2).with_filter(Filter { group: 2, mask: 2 }))
        .unwrap();
    assert_eq!(world.visit_contacts(|_, _, _| panic!("layers")).contacts, 0);
    world.set_collider(b, square(1).with_filter(blue)).unwrap();
    *world.body_mut(b).unwrap().position = Vec2::ZERO;
    let contained = world.visit_contacts(|c, _, _| {
        assert_eq!((c.normal, c.depth), (Normal::PosX, 3));
    });
    assert_eq!(contained.contacts, 1);
}

#[test]
fn broad_phase_uses_both_axes_and_widens_before_arithmetic() {
    for vertical in [false, true] {
        let mut world = World::with_capacity(64, 64).unwrap();
        for i in 0..64 {
            let p = if vertical {
                Vec2::from_raw(0, i * 4)
            } else {
                Vec2::from_raw(i * 4, 0)
            };
            let id = world.spawn(p, Vec2::ZERO, ()).unwrap();
            world.set_collider(id, square(1)).unwrap();
        }
        let stats = world.visit_contacts(|_, _, _| panic!("gap"));
        assert_eq!((stats.candidates, stats.contacts), (0, 0));
    }
    let mut world = World::with_capacity(2, 2).unwrap();
    let p = Vec2::from_raw(i32::MAX, i32::MIN);
    let a = world.spawn(p, Vec2::ZERO, ()).unwrap();
    let b = world.spawn(p, Vec2::ZERO, ()).unwrap();
    world.set_collider(a, square(i32::MAX)).unwrap();
    world.set_collider(b, square(i32::MAX)).unwrap();
    let stats = world.visit_contacts(|c, _, _| {
        assert_eq!((c.normal, c.depth), (Normal::PosX, u32::MAX - 1));
        assert_eq!(c.separated_position(b, p), Some(p));
        assert_eq!(
            c.separated_position(a, p),
            Some(Vec2::from_raw(i32::MIN + 1, i32::MIN))
        );
    });
    assert_eq!(stats.contacts, 1);
    world.body_mut(b).unwrap().position.x = i32::MIN;
    assert_eq!(
        world
            .visit_contacts(|_, _, _| panic!("opposite extremes"))
            .contacts,
        0
    );
}

#[derive(Clone, Copy)]
struct ReferenceBody {
    id: Entity,
    pos: Vec2,
    vel: Vec2,
    shape: Option<Collider>,
}

// Независимый эталон через края двух интервалов и оба возможных выталкивания.
fn distance(a: i32, ha: i32, b: i32, hb: i32) -> i64 {
    let (a, ha, b, hb) = (i64::from(a), i64::from(ha), i64::from(b), i64::from(hb));
    ((a + ha) - (b - hb)).min((b + hb) - (a - ha))
}

fn reference_hits(bodies: &[ReferenceBody]) -> BTreeMap<(Entity, Entity), (Normal, u32)> {
    let mut hits = BTreeMap::new();
    for (i, first) in bodies.iter().enumerate() {
        for second in &bodies[i + 1..] {
            let (a, b) = if first.id < second.id {
                (first, second)
            } else {
                (second, first)
            };
            let (Some(ca), Some(cb)) = (a.shape, b.shape) else {
                continue;
            };
            let (fa, fb) = (ca.filter(), cb.filter());
            if fa.group & fb.mask == 0 || fb.group & fa.mask == 0 {
                continue;
            }
            let dx = distance(a.pos.x, ca.half_size().x, b.pos.x, cb.half_size().x);
            let dy = distance(a.pos.y, ca.half_size().y, b.pos.y, cb.half_size().y);
            if dx.min(dy) > 0 {
                let normal = match (dx <= dy, a.pos, b.pos) {
                    (true, p, q) if q.x < p.x => Normal::NegX,
                    (true, _, _) => Normal::PosX,
                    (false, p, q) if q.y < p.y => Normal::NegY,
                    _ => Normal::PosY,
                };
                hits.insert((a.id, b.id), (normal, dx.min(dy) as u32));
            }
        }
    }
    hits
}

struct Sequence(u32);

impl Sequence {
    fn number(&mut self, max: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((u64::from(self.0) * u64::from(max)) >> 32) as u32
    }

    fn vector(&mut self, span: i32) -> Vec2 {
        let width = (2 * span + 1) as u32;
        Vec2::from_raw(
            self.number(width) as i32 - span,
            self.number(width) as i32 - span,
        )
    }

    fn collider(&mut self) -> Collider {
        let half = Vec2::from_raw(self.number(18) as i32 + 1, self.number(18) as i32 + 1);
        Collider::new(half).unwrap().with_filter(Filter {
            group: 1 << self.number(3),
            mask: self.number(8),
        })
    }

    fn spawn(&mut self, world: &mut World) -> ReferenceBody {
        let pos = self.vector(45);
        let vel = self.vector(2);
        let id = world.spawn(pos, vel, ()).unwrap();
        let shape = self.collider();
        world.set_collider(id, shape).unwrap();
        ReferenceBody {
            id,
            pos,
            vel,
            shape: Some(shape),
        }
    }
}

#[test]
fn sweep_matches_all_pairs_across_moves_deletions_and_slot_reuse() {
    let mut seq = Sequence(0x7061_6972);
    let mut world = World::with_capacity(64, 64).unwrap();
    let mut model: Vec<_> = (0..64).map(|_| seq.spawn(&mut world)).collect();
    let mut total_contacts = 0;
    for _ in 0..80 {
        for _ in 0..5 {
            let k = seq.number(model.len() as u32) as usize;
            let old = model[k].id;
            match seq.number(4) {
                0 => {
                    world.despawn(old).unwrap();
                    model[k] = seq.spawn(&mut world);
                    assert!(world.body(old).is_none());
                }
                1 => {
                    assert_eq!(world.remove_collider(old).unwrap(), model[k].shape.take());
                }
                2 => {
                    let shape = seq.collider();
                    world.set_collider(old, shape).unwrap();
                    model[k].shape = Some(shape);
                }
                _ => {
                    model[k].pos = seq.vector(35);
                    *world.body_mut(old).unwrap().position = model[k].pos;
                }
            }
        }
        world.step();
        for body in &mut model {
            body.pos = body.pos.saturating_add(body.vel);
        }
        let mut actual = BTreeMap::new();
        let stats = world.visit_contacts(|c, _, _| {
            assert!(actual.insert((c.a, c.b), (c.normal, c.depth)).is_none());
        });
        assert_eq!(actual, reference_hits(&model));
        assert_eq!(stats.contacts, actual.len() as u64);
        total_contacts += stats.contacts;
    }
    assert!(total_contacts > 100);
}

#[test]
fn clock_accounts_for_fraction_and_overload_separately() {
    let ms = Duration::from_millis;
    assert!(matches!(
        FixedClock::new(Duration::ZERO, 3),
        Err(Error::InvalidClock)
    ));
    assert!(matches!(
        FixedClock::new(ms(10), 0),
        Err(Error::InvalidClock)
    ));
    let mut clock = FixedClock::new(ms(10), 3).unwrap();
    assert_eq!(clock.tick_duration(), ms(10));
    assert_eq!(clock.advance(ms(7)).ticks, 0);
    let batch = clock.advance(ms(48));
    assert_eq!(
        (batch.ticks, batch.dropped, batch.remainder),
        (3, ms(20), ms(5))
    );
    assert_eq!(clock.advance(ms(0)).ticks, 0);
    assert_eq!(clock.advance(ms(5)).ticks, 1);
    assert_eq!(clock.advance(ms(30)).remainder, Duration::ZERO);

    let mut big = FixedClock::new(Duration::MAX, 1).unwrap();
    big.advance(Duration::MAX - Duration::from_nanos(1));
    let batch = big.advance(Duration::MAX);
    assert_eq!(batch.ticks, 1);
    assert_eq!(batch.remainder, Duration::MAX - Duration::from_nanos(1));
    let mut tiny = FixedClock::new(Duration::from_nanos(1), 1).unwrap();
    assert_eq!(
        tiny.advance(Duration::MAX).dropped,
        Duration::MAX - Duration::from_nanos(1)
    );
}
