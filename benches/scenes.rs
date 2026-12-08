use kinet2d::{Collider, ContactStats, Vec2, World};
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

struct CountAlloc;
static CALLS: AtomicU64 = AtomicU64::new(0);

#[global_allocator]
static ALLOC: CountAlloc = CountAlloc;

// SAFETY: все операции делегируются System с исходными указателями и Layout.
// Счётчик атомарный, обработчики аллокатора сами память не выделяют.
unsafe impl GlobalAlloc for CountAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        CALLS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }
}

fn verify_allocations() {
    let mut world = World::with_capacity(128, 128).unwrap();
    let square = Collider::new(Vec2::from_units(1, 1)).unwrap();
    let before = CALLS.load(Ordering::Relaxed);
    for _ in 0..4 {
        for _ in 0..128 {
            let id = world.spawn(Vec2::ZERO, Vec2::from_raw(1, 0), ()).unwrap();
            world.set_collider(id, square).unwrap();
        }
        world.step();
        assert_eq!(
            world
                .visit_contacts(|c, _, _| {
                    black_box(c);
                })
                .contacts,
            8128
        );
        loop {
            let next = world.bodies().next().map(|b| b.entity);
            let Some(id) = next else { break };
            world.remove_collider(id).unwrap();
            world.despawn(id).unwrap();
        }
    }
    let allocations = CALLS.load(Ordering::Relaxed) - before;
    assert_eq!(allocations, 0);
    println!("spawn / attach / step / contacts / detach / despawn: {allocations} allocations");
}

fn tick(world: &mut World, detect: bool) -> ContactStats {
    black_box(&mut *world).step();
    if detect {
        world.visit_contacts(|c, _, _| {
            black_box(c);
        })
    } else {
        ContactStats::default()
    }
}

fn measure(label: &str, count: usize, columns: usize, spacing: i32, detect: bool, ticks: u32) {
    let mut world = World::with_capacity(count, if detect { count } else { 0 }).unwrap();
    let square = Collider::new(Vec2::from_units(1, 1)).unwrap();
    for i in 0..count {
        let p = Vec2::from_units(
            (i % columns) as i32 * spacing,
            (i / columns) as i32 * spacing,
        );
        let id = world.spawn(p, Vec2::from_raw(1, 0), ()).unwrap();
        if detect {
            world.set_collider(id, square).unwrap();
        }
    }
    for _ in 0..12 {
        black_box(tick(&mut world, detect));
    }
    let mut samples = [0; 9];
    let mut stats = ContactStats::default();
    let before = CALLS.load(Ordering::Relaxed);
    for sample in &mut samples {
        let start = Instant::now();
        for _ in 0..ticks {
            stats = black_box(tick(&mut world, detect));
        }
        *sample = start.elapsed().as_nanos() / u128::from(ticks);
    }
    let allocations = CALLS.load(Ordering::Relaxed) - before;
    assert_eq!(allocations, 0);
    samples.sort_unstable();
    println!("{label:12}  N={count:5}  C={:5}  ns/tick={:9}  bytes={:7}  candidates={:7}  contacts={:6}  alloc={allocations}",
        world.collider_count(), samples[samples.len() / 2], world.reserved_bytes(), stats.candidates, stats.contacts);
}

fn main() {
    verify_allocations();
    measure("motion", 10_000, 100, 4, false, 500);
    measure("grid", 4096, 64, 4, true, 12);
    measure("pile", 256, 1, 0, true, 24);
}
