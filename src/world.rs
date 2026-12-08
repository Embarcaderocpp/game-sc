use alloc::vec::Vec;
use core::mem::size_of;

use crate::collision::{self, Attached, Start};
use crate::{Collider, Contact, ContactStats, Error, Vec2};

const NONE: u32 = u32::MAX;

/// Неизменный идентификатор живой сущности. Используйте его только в выдавшем мире.
/// После удаления поколение меняется, в том числе при повторном занятии слота.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct Entity {
    slot: u32,
    generation: u32,
}

impl Entity {
    /// Номер слота. После удаления номер может получить другая сущность.
    pub const fn slot(self) -> u32 {
        self.slot
    }

    /// Поколение, с которым сущность заняла слот.
    pub const fn generation(self) -> u32 {
        self.generation
    }
}

struct Slot {
    generation: u32,
    dense: u32,
    // В живом слоте — индекс коллайдера, в свободном — следующий свободный слот.
    collider_or_next: u32,
}

/// Представление сущности для чтения. Позиция и скорость скопированы из массивов мира.
pub struct Body<'a, T> {
    /// Идентификатор сущности.
    pub entity: Entity,
    /// Текущий центр тела.
    pub position: Vec2,
    /// Смещение за один тик.
    pub velocity: Vec2,
    /// Пользовательские данные.
    pub data: &'a T,
}

/// Представление сущности с эксклюзивным доступом к её данным.
pub struct BodyMut<'a, T> {
    /// Идентификатор сущности.
    pub entity: Entity,
    /// Текущий центр тела.
    pub position: &'a mut Vec2,
    /// Смещение за один тик.
    pub velocity: &'a mut Vec2,
    /// Пользовательские данные.
    pub data: &'a mut T,
}

/// Мир с жёсткими лимитами и плотными массивами. Тип `T` задаёт игровое
/// состояние одной сущности. Тип `()` занимает ноль байт.
pub struct World<T = ()> {
    entity_limit: usize,
    collider_limit: usize,
    free: u32,
    slots: Vec<Slot>,
    owners: Vec<u32>,
    positions: Vec<Vec2>,
    velocities: Vec<Vec2>,
    data: Vec<T>,
    colliders: Vec<Attached>,
    starts: Vec<Start>,
}

impl<T> World<T> {
    /// Единовременно резервирует память под указанные пределы, включая поиск контактов.
    /// Допустимы нулевые пределы. Число коллайдеров ограничено числом сущностей.
    /// Ошибки выделения памяти и конфигурации возвращаются до создания мира.
    pub fn with_capacity(entities: usize, colliders: usize) -> Result<Self, Error> {
        if entities > u32::MAX as usize || colliders > entities {
            return Err(Error::InvalidLimits);
        }
        Ok(Self {
            entity_limit: entities,
            collider_limit: colliders,
            free: NONE,
            slots: buffer(entities)?,
            owners: buffer(entities)?,
            positions: buffer(entities)?,
            velocities: buffer(entities)?,
            data: buffer(entities)?,
            colliders: buffer(colliders)?,
            starts: buffer(colliders)?,
        })
    }

    /// Число живых сущностей.
    pub fn len(&self) -> usize {
        self.owners.len()
    }

    /// Истина для мира без живых сущностей.
    pub fn is_empty(&self) -> bool {
        self.owners.is_empty()
    }

    /// Число прикреплённых коллайдеров.
    pub fn collider_count(&self) -> usize {
        self.colliders.len()
    }

    /// Сумма `capacity * size_of::<элемент>()` для всех массивов. Включает резерв,
    /// исключает заголовки аллокатора, значение `World` и вложенные выделения `T`.
    pub fn reserved_bytes(&self) -> usize {
        bytes(&self.slots)
            + bytes(&self.owners)
            + bytes(&self.positions)
            + bytes(&self.velocities)
            + bytes(&self.data)
            + bytes(&self.colliders)
            + bytes(&self.starts)
    }

    /// Создаёт сущность без коллайдера. Позиция и скорость указаны в субпикселях,
    /// скорость — за один тик. При исчерпании лимита возвращает [`Error::EntityLimit`].
    pub fn spawn(&mut self, position: Vec2, velocity: Vec2, data: T) -> Result<Entity, Error> {
        let dense = self.len() as u32;
        let owner = if self.free != NONE {
            let owner = self.free;
            let slot = &mut self.slots[owner as usize];
            self.free = slot.collider_or_next;
            slot.dense = dense;
            slot.collider_or_next = NONE;
            owner
        } else {
            if self.slots.len() == self.entity_limit {
                return Err(Error::EntityLimit);
            }
            let owner = self.slots.len() as u32;
            self.slots.push(Slot {
                generation: 1,
                dense,
                collider_or_next: NONE,
            });
            owner
        };
        self.positions.push(position);
        self.velocities.push(velocity);
        self.owners.push(owner);
        self.data.push(data);
        Ok(self.id(owner))
    }

    /// Удаляет сущность вместе с коллайдером и возвращает её игровые данные.
    /// Повторное удаление возвращает `None`. Порядок обхода тел может измениться.
    pub fn despawn(&mut self, entity: Entity) -> Option<T> {
        let dense = self.locate(entity)?;
        let owner = entity.slot as usize;
        self.detach(owner);
        self.positions.swap_remove(dense);
        self.velocities.swap_remove(dense);
        self.owners.swap_remove(dense);
        let data = self.data.swap_remove(dense);
        if dense < self.len() {
            let moved = &mut self.slots[self.owners[dense] as usize];
            moved.dense = dense as u32;
            if moved.collider_or_next != NONE {
                self.colliders[moved.collider_or_next as usize].body = dense as u32;
            }
        }
        let slot = &mut self.slots[owner];
        slot.dense = NONE;
        // Выбывший после максимального поколения слот больше не выдаётся.
        if let Some(next_generation) = slot.generation.checked_add(1) {
            slot.generation = next_generation;
            slot.collider_or_next = self.free;
            self.free = entity.slot;
        }
        Some(data)
    }

    /// Находит сущность за O(1). Устаревший идентификатор даёт `None`.
    pub fn body(&self, entity: Entity) -> Option<Body<'_, T>> {
        Some(self.view(entity, self.locate(entity)?))
    }

    /// Даёт изменяемый доступ к состоянию живой сущности за O(1).
    pub fn body_mut(&mut self, entity: Entity) -> Option<BodyMut<'_, T>> {
        let i = self.locate(entity)?;
        Some(BodyMut {
            entity,
            position: &mut self.positions[i],
            velocity: &mut self.velocities[i],
            data: &mut self.data[i],
        })
    }

    /// Обходит тела в плотном порядке без выделения памяти.
    pub fn bodies(&self) -> impl ExactSizeIterator<Item = Body<'_, T>> {
        self.owners
            .iter()
            .enumerate()
            .map(|(i, &owner)| self.view(self.id(owner), i))
    }

    /// Обходит тела для игровой системы, меняющей позиции, скорости или данные.
    pub fn bodies_mut(&mut self) -> impl ExactSizeIterator<Item = BodyMut<'_, T>> {
        let slots = &self.slots;
        self.owners
            .iter()
            .zip(&mut self.positions)
            .zip(&mut self.velocities)
            .zip(&mut self.data)
            .map(move |(((&owner, position), velocity), data)| {
                let entity = Entity {
                    slot: owner,
                    generation: slots[owner as usize].generation,
                };
                BodyMut {
                    entity,
                    position,
                    velocity,
                    data,
                }
            })
    }

    /// Продвигает мир на один тик. Каждая позиция получает прибавку скорости
    /// с насыщением у границ `i32`. Читает только массивы позиций и скоростей.
    pub fn step(&mut self) {
        for (position, &velocity) in self.positions.iter_mut().zip(&self.velocities) {
            *position = position.saturating_add(velocity);
        }
    }

    /// Добавляет или заменяет коллайдер. Замену можно выполнить и при полном лимите.
    pub fn set_collider(&mut self, entity: Entity, shape: Collider) -> Result<(), Error> {
        let body = self.locate(entity).ok_or(Error::UnknownEntity)? as u32;
        let index = &mut self.slots[entity.slot as usize].collider_or_next;
        if *index != NONE {
            self.colliders[*index as usize].shape = shape;
        } else {
            if self.colliders.len() == self.collider_limit {
                return Err(Error::ColliderLimit);
            }
            *index = self.colliders.len() as u32;
            self.colliders.push(Attached { body, shape });
        }
        Ok(())
    }

    /// Возвращает текущий коллайдер живой сущности, если он установлен.
    pub fn collider(&self, entity: Entity) -> Option<Collider> {
        self.locate(entity)?;
        let index = self.slots[entity.slot as usize].collider_or_next;
        self.colliders.get(index as usize).map(|a| a.shape)
    }

    /// Снимает коллайдер, сохраняя сущность. Возвращает прежний коллайдер,
    /// `None` для пустого слота или [`Error::UnknownEntity`] для устаревшего ID.
    pub fn remove_collider(&mut self, entity: Entity) -> Result<Option<Collider>, Error> {
        self.locate(entity).ok_or(Error::UnknownEntity)?;
        Ok(self.detach(entity.slot as usize))
    }

    /// Передаёт обработчику каждое строгое AABB-пересечение ровно один раз,
    /// вместе с данными `a` и `b`. Касание границ не даёт контакта.
    /// Выполняет поиск для текущих координат, в том числе после [`Self::body_mut`].
    /// Для изменения структуры мира сохраните нужные ID и примените изменения после обхода.
    pub fn visit_contacts(&mut self, mut visit: impl FnMut(Contact, &T, &T)) -> ContactStats {
        let owners = &self.owners;
        let slots = &self.slots;
        let positions = &self.positions;
        let data = &self.data;
        collision::visit(
            &self.colliders,
            positions,
            &mut self.starts,
            |i, j, axis, depth| {
                let (a, b) = if owners[i] < owners[j] {
                    (i, j)
                } else {
                    (j, i)
                };
                let id = |k: usize| Entity {
                    slot: owners[k],
                    generation: slots[owners[k] as usize].generation,
                };
                let contact = Contact {
                    a: id(a),
                    b: id(b),
                    normal: axis.normal(positions[a], positions[b]),
                    depth,
                };
                visit(contact, &data[a], &data[b]);
            },
        )
    }

    fn id(&self, owner: u32) -> Entity {
        Entity {
            slot: owner,
            generation: self.slots[owner as usize].generation,
        }
    }

    fn locate(&self, entity: Entity) -> Option<usize> {
        let slot = self.slots.get(entity.slot as usize)?;
        (slot.generation == entity.generation && slot.dense != NONE).then_some(slot.dense as usize)
    }

    fn view(&self, entity: Entity, i: usize) -> Body<'_, T> {
        Body {
            entity,
            position: self.positions[i],
            velocity: self.velocities[i],
            data: &self.data[i],
        }
    }

    fn detach(&mut self, owner: usize) -> Option<Collider> {
        let index = self.slots[owner].collider_or_next;
        if index == NONE {
            return None;
        }
        self.slots[owner].collider_or_next = NONE;
        let i = index as usize;
        let removed = self.colliders.swap_remove(i);
        if let Some(moved) = self.colliders.get(i) {
            let moved_owner = self.owners[moved.body as usize];
            self.slots[moved_owner as usize].collider_or_next = index;
        }
        Some(removed.shape)
    }
}

fn buffer<T>(capacity: usize) -> Result<Vec<T>, Error> {
    let mut vec = Vec::new();
    vec.try_reserve_exact(capacity)
        .map_err(|_| Error::Allocation)?;
    Ok(vec)
}

fn bytes<T>(vec: &Vec<T>) -> usize {
    vec.capacity() * size_of::<T>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhausted_generations_retire_a_slot() {
        let mut world = World::with_capacity(2, 0).unwrap();
        let original = world.spawn(Vec2::ZERO, Vec2::ZERO, ()).unwrap();
        world.slots[original.slot as usize].generation = u32::MAX;
        let last = Entity {
            generation: u32::MAX,
            ..original
        };
        assert!(world.despawn(last).is_some());
        let next = world.spawn(Vec2::ZERO, Vec2::ZERO, ()).unwrap();
        assert_ne!(original.slot, next.slot);
        assert!(world.body(original).is_none());
        assert!(world.body(last).is_none());
        assert_eq!(
            world.spawn(Vec2::ZERO, Vec2::ZERO, ()),
            Err(Error::EntityLimit)
        );
    }
}
