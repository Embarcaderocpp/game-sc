use alloc::vec::Vec;

use crate::{Entity, Error, Vec2};

/// Два 32-битных набора слоёв. Обе стороны пары должны разрешить контакт.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Filter {
    /// Слои, к которым принадлежит объект.
    pub group: u32,
    /// Слои, с которыми объект может взаимодействовать.
    pub mask: u32,
}

impl Filter {
    /// Членство во всех слоях и приём всех слоёв.
    pub const ALL: Self = Self {
        group: u32::MAX,
        mask: u32::MAX,
    };

    /// Проверяет взаимное разрешение двух фильтров.
    pub const fn allows(self, other: Self) -> bool {
        self.mask & other.group != 0 && other.mask & self.group != 0
    }
}

/// Прямоугольник с центром в позиции сущности и сторонами вдоль осей (AABB).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Collider {
    half_size: Vec2,
    filter: Filter,
}

impl Collider {
    /// Принимает положительные полуразмеры в субпикселях. Исходный фильтр — [`Filter::ALL`].
    pub fn new(half_size: Vec2) -> Result<Self, Error> {
        if half_size.x <= 0 || half_size.y <= 0 {
            return Err(Error::InvalidHalfSize);
        }
        Ok(Self {
            half_size,
            filter: Filter::ALL,
        })
    }

    /// Возвращает копию с заданными слоями.
    pub const fn with_filter(self, filter: Filter) -> Self {
        Self { filter, ..self }
    }

    /// Половина ширины и высоты, в субпикселях.
    pub const fn half_size(self) -> Vec2 {
        self.half_size
    }

    /// Текущие слои коллайдера.
    pub const fn filter(self) -> Filter {
        self.filter
    }
}

/// Направление кратчайшего смещения второго тела из первого.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Normal {
    /// В сторону уменьшения X.
    NegX,
    /// В сторону увеличения X.
    PosX,
    /// В сторону уменьшения Y.
    NegY,
    /// В сторону увеличения Y.
    PosY,
}

/// Одно строгое пересечение. При перемещении `b` вдоль `normal` на `depth`
/// прямоугольники будут касаться, если координаты допускают такое смещение.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Contact {
    /// Сущность с меньшим номером слота.
    pub a: Entity,
    /// Сущность с большим номером слота.
    pub b: Entity,
    /// Нормаль от `a` к `b`. При равных глубинах выбирается X,
    /// при равных координатах на выбранной оси — положительное направление.
    pub normal: Normal,
    /// Глубина проникновения в субпикселях, всегда больше нуля.
    pub depth: u32,
}

impl Contact {
    /// Смещает одну из двух сущностей на полную глубину контакта, считая
    /// вторую неподвижной. Возвращает скорректированный центр с насыщением,
    /// для постороннего ID — `None`. Применяйте к позиции на момент контакта.
    pub fn separated_position(self, entity: Entity, mut position: Vec2) -> Option<Vec2> {
        let depth = if entity == self.b {
            i64::from(self.depth)
        } else if entity == self.a {
            -i64::from(self.depth)
        } else {
            return None;
        };
        let (coord, delta) = match self.normal {
            Normal::NegX => (&mut position.x, -depth),
            Normal::PosX => (&mut position.x, depth),
            Normal::NegY => (&mut position.y, -depth),
            Normal::PosY => (&mut position.y, depth),
        };
        *coord = (i64::from(*coord) + delta).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        Some(position)
    }
}

/// Счётчики одного прохода поиска контактов.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ContactStats {
    /// Число пар с перекрытием проекций на выбранной оси до проверки слоёв.
    pub candidates: u64,
    /// Число пересечений, переданных обработчику.
    pub contacts: u64,
}

pub(crate) struct Attached {
    pub body: u32,
    pub shape: Collider,
}

pub(crate) struct Start {
    min: i64,
    collider: u32,
}

#[derive(Clone, Copy)]
pub(crate) enum Axis {
    X,
    Y,
}

impl Axis {
    fn coord(self, point: Vec2) -> i32 {
        match self {
            Self::X => point.x,
            Self::Y => point.y,
        }
    }

    pub(crate) fn normal(self, from: Vec2, to: Vec2) -> Normal {
        match self {
            Self::X if to.x < from.x => Normal::NegX,
            Self::X => Normal::PosX,
            Self::Y if to.y < from.y => Normal::NegY,
            Self::Y => Normal::PosY,
        }
    }
}

fn sweep_axis(shapes: &[Attached], positions: &[Vec2]) -> Axis {
    let mut lo = positions[shapes[0].body as usize];
    let mut hi = lo;
    for shape in &shapes[1..] {
        let p = positions[shape.body as usize];
        lo.x = lo.x.min(p.x);
        hi.x = hi.x.max(p.x);
        lo.y = lo.y.min(p.y);
        hi.y = hi.y.max(p.y);
    }
    if hi.y.abs_diff(lo.y) > hi.x.abs_diff(lo.x) {
        Axis::Y
    } else {
        Axis::X
    }
}

// Расширенная арифметика сохраняет точные границы даже для крайних i32.
// Сумма полуразмеров минус расстояние верна и при полном вложении прямоугольника.
fn penetration(a: Vec2, ha: Vec2, b: Vec2, hb: Vec2) -> Option<(Axis, u32)> {
    let x = i64::from(ha.x) + i64::from(hb.x) - i64::from(a.x.abs_diff(b.x));
    let y = i64::from(ha.y) + i64::from(hb.y) - i64::from(a.y.abs_diff(b.y));
    if x <= 0 || y <= 0 {
        None
    } else if x <= y {
        Some((Axis::X, x as u32))
    } else {
        Some((Axis::Y, y as u32))
    }
}

pub(crate) fn visit(
    shapes: &[Attached],
    positions: &[Vec2],
    starts: &mut Vec<Start>,
    mut hit: impl FnMut(usize, usize, Axis, u32),
) -> ContactStats {
    let mut stats = ContactStats::default();
    if shapes.len() < 2 {
        return stats;
    }

    let axis = sweep_axis(shapes, positions);
    starts.clear();
    for (i, attached) in shapes.iter().enumerate() {
        let center = axis.coord(positions[attached.body as usize]);
        let half = axis.coord(attached.shape.half_size);
        starts.push(Start {
            min: i64::from(center) - i64::from(half),
            collider: i as u32,
        });
    }
    starts.sort_unstable_by_key(|s| (s.min, s.collider));

    for (i, start) in starts.iter().enumerate() {
        let a = &shapes[start.collider as usize];
        let ia = a.body as usize;
        let pa = positions[ia];
        let end = i64::from(axis.coord(pa)) + i64::from(axis.coord(a.shape.half_size));
        for next in &starts[i + 1..] {
            if next.min >= end {
                break;
            }
            stats.candidates += 1;
            let b = &shapes[next.collider as usize];
            if a.shape.filter.allows(b.shape.filter) {
                let ib = b.body as usize;
                if let Some((axis, depth)) =
                    penetration(pa, a.shape.half_size, positions[ib], b.shape.half_size)
                {
                    stats.contacts += 1;
                    hit(ia, ib, axis, depth);
                }
            }
        }
    }
    stats
}
