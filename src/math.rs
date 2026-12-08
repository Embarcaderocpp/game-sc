/// Число целочисленных субпикселей в одной единице мира.
pub const SUBPIXELS: i32 = 256;

/// Смещение, позиция или скорость за тик. Компоненты хранятся в субпикселях.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Vec2 {
    /// Горизонтальная компонента в субпикселях.
    pub x: i32,
    /// Вертикальная компонента в субпикселях.
    pub y: i32,
}

impl Vec2 {
    /// Нулевой вектор.
    pub const ZERO: Self = Self::from_raw(0, 0);

    /// Создаёт вектор из точного числа субпикселей.
    pub const fn from_raw(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// Переводит целые единицы мира в субпиксели с насыщением у границ `i32`.
    pub const fn from_units(x: i32, y: i32) -> Self {
        Self::from_raw(x.saturating_mul(SUBPIXELS), y.saturating_mul(SUBPIXELS))
    }

    /// Возвращает компоненты в единицах мира для внешнего кода.
    pub fn to_units(self) -> (f64, f64) {
        (
            f64::from(self.x) / f64::from(SUBPIXELS),
            f64::from(self.y) / f64::from(SUBPIXELS),
        )
    }

    /// Покомпонентное сложение с насыщением на границах диапазона.
    #[inline]
    pub const fn saturating_add(self, other: Self) -> Self {
        Self::from_raw(
            self.x.saturating_add(other.x),
            self.y.saturating_add(other.y),
        )
    }
}
