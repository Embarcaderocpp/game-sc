use core::time::Duration;
use kinet2d::{Collider, Error, Filter, FixedClock, Vec2, World};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Player,
    Coin,
    Wall,
}

fn main() -> Result<(), Error> {
    const PLAYER: u32 = 1;
    const SCENERY: u32 = 2;
    let mut world = World::with_capacity(3, 3)?;
    let mut clock = FixedClock::new(Duration::from_millis(10), 5)?;
    let player = world.spawn(Vec2::ZERO, Vec2::from_raw(128, 0), Kind::Player)?;
    let coin = world.spawn(Vec2::from_units(3, 0), Vec2::ZERO, Kind::Coin)?;
    let wall = world.spawn(Vec2::from_units(8, 0), Vec2::ZERO, Kind::Wall)?;

    let square = Collider::new(Vec2::from_units(1, 1))?;
    let scenery = square.with_filter(Filter {
        group: SCENERY,
        mask: PLAYER,
    });
    world.set_collider(
        player,
        square.with_filter(Filter {
            group: PLAYER,
            mask: SCENERY,
        }),
    )?;
    world.set_collider(coin, scenery)?;
    world.set_collider(wall, scenery)?;

    // Игра передаёт время кадра. Для примера воспроизводим 200 мс без ожидания.
    let mut ticks = 0;
    let mut score = 0;
    for frame_ms in [7, 13, 39, 41, 20, 20, 20, 40] {
        let batch = clock.advance(Duration::from_millis(frame_ms));
        for _ in 0..batch.ticks {
            world.step();
            let mut pickup = None;
            let mut wall_contact = None;
            world.visit_contacts(|hit, a, b| match (a, b) {
                (Kind::Player, Kind::Coin) => pickup = Some(hit.b),
                (Kind::Coin, Kind::Player) => pickup = Some(hit.a),
                (Kind::Player, Kind::Wall) | (Kind::Wall, Kind::Player) => wall_contact = Some(hit),
                _ => {}
            });
            if pickup.and_then(|id| world.despawn(id)).is_some() {
                score += 1;
            }
            if let Some(hit) = wall_contact {
                let body = world.body_mut(player).expect("живой игрок");
                *body.position = hit
                    .separated_position(player, *body.position)
                    .expect("контакт игрока");
                body.velocity.x = 0;
            }
            ticks += 1;
        }
    }

    let position = world.body(player).expect("живой игрок").position;
    assert_eq!((ticks, score, position), (20, 1, Vec2::from_units(6, 0)));
    println!(
        "Тиков {ticks}, счёт {score}, позиция игрока {:?}",
        position.to_units()
    );
    Ok(())
}
