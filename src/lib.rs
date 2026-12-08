//! Модуль симуляции 2D-игр с фиксированным шагом и заранее выделяемой памятью.
//!
//! [`World<T>`] хранит сущности и их игровые данные, [`FixedClock`] переводит
//! время кадра в число шагов. Координаты и скорость заданы в субпикселях
//! (256 на единицу мира). Положительная скорость действует в сторону роста оси.
//!
//! ```
//! use kinet2d::{Collider, Error, FixedClock, Vec2, World};
//! use core::time::Duration;
//!
//! # fn main() -> Result<(), Error> {
//! let mut world = World::with_capacity(16, 2)?;
//! let player = world.spawn(Vec2::ZERO, Vec2::from_raw(128, 0), "игрок")?;
//! let coin = world.spawn(Vec2::from_units(3, 0), Vec2::ZERO, "монета")?;
//! let square = Collider::new(Vec2::from_units(1, 1))?;
//! world.set_collider(player, square)?;
//! world.set_collider(coin, square)?;
//!
//! let mut clock = FixedClock::new(Duration::from_millis(10), 4)?;
//! let mut collected = None;
//! for _ in 0..clock.advance(Duration::from_millis(30)).ticks {
//!     world.step();
//!     world.visit_contacts(|hit, _, _| {
//!         if hit.a == player && hit.b == coin { collected = Some(coin); }
//!     });
//! }
//! assert_eq!(collected.and_then(|id| world.despawn(id)), Some("монета"));
//! # Ok(()) }
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

mod clock;
mod collision;
mod math;
mod world;

pub use clock::{FixedClock, TickBatch};
pub use collision::{Collider, Contact, ContactStats, Filter, Normal};
pub use math::{Vec2, SUBPIXELS};
pub use world::{Body, BodyMut, Entity, World};

/// Возможные ошибки конфигурации и изменения мира.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// Лимит коллайдеров больше лимита сущностей или индекс не помещается в `u32`.
    InvalidLimits,
    /// Аллокатор отклонил запрос либо размер массива превышает возможности платформы.
    Allocation,
    /// Лимит сущностей исчерпан и свободного слота нет.
    EntityLimit,
    /// Все места для коллайдеров заняты.
    ColliderLimit,
    /// Сущность с таким идентификатором отсутствует в данном мире.
    UnknownEntity,
    /// Обе компоненты полуразмера коллайдера должны быть положительными.
    InvalidHalfSize,
    /// Длительность шага и предел догоняющих шагов должны быть положительными.
    InvalidClock,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::InvalidLimits => "invalid entity or collider capacity",
            Self::Allocation => "unable to reserve world storage",
            Self::EntityLimit => "entity capacity reached",
            Self::ColliderLimit => "collider capacity reached",
            Self::UnknownEntity => "unknown entity",
            Self::InvalidHalfSize => "collider half sizes must be positive",
            Self::InvalidClock => "tick duration and catch-up limit must be positive",
        })
    }
}

impl core::error::Error for Error {}
