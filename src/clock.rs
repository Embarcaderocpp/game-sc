use core::time::Duration;

use crate::Error;

/// Результат обработки времени одного кадра.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TickBatch {
    /// Число полных шагов, которые следует выполнить сейчас.
    pub ticks: u32,
    /// Время целых шагов сверх лимита. Его можно записать в телеметрию.
    pub dropped: Duration,
    /// Неполный шаг, сохранённый для следующего кадра.
    pub remainder: Duration,
}

/// Аккумулятор времени с ограничением догоняющих шагов.
#[derive(Clone, Debug)]
pub struct FixedClock {
    tick: Duration,
    max_ticks: u32,
    remainder: Duration,
}

impl FixedClock {
    /// Создаёт часы. Нулевой `tick` или `max_ticks` возвращает [`Error::InvalidClock`].
    pub fn new(tick: Duration, max_ticks: u32) -> Result<Self, Error> {
        if tick.is_zero() || max_ticks == 0 {
            return Err(Error::InvalidClock);
        }
        Ok(Self {
            tick,
            max_ticks,
            remainder: Duration::ZERO,
        })
    }

    /// Длительность одного шага симуляции.
    pub fn tick_duration(&self) -> Duration {
        self.tick
    }

    /// Прибавляет прошедшее время. Даже после длинной паузы сохраняет фазу шага.
    pub fn advance(&mut self, elapsed: Duration) -> TickBatch {
        let tick = self.tick.as_nanos();
        let total = self.remainder.as_nanos() + elapsed.as_nanos();
        let due = total / tick;
        let ticks = due.min(u128::from(self.max_ticks)) as u32;
        self.remainder = duration_from_nanos(total % tick);
        let dropped = duration_from_nanos((due - u128::from(ticks)) * tick);
        TickBatch {
            ticks,
            dropped,
            remainder: self.remainder,
        }
    }
}

// Каждая возвращаемая длительность помещается в Duration. Остаток меньше
// шага, а потерянное время не больше elapsed, поскольку max_ticks >= 1.
fn duration_from_nanos(nanos: u128) -> Duration {
    const BILLION: u128 = 1_000_000_000;
    Duration::new((nanos / BILLION) as u64, (nanos % BILLION) as u32)
}
