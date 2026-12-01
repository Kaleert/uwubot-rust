//! Расчет задержек для ретритов, управляемых приложением.

use std::time::Duration;
/// Вычисляет экспоненциальные задержки повторного использования с фиксированным потолком.
///
/// Звонящие выбирают, какие запросы могут быть повторно проверены.Двусмысленная транспортная ошибка может
/// произойти после того, как Telegram уже подала запрос.
#[derive(Debug, Clone, Copy)]
pub struct ExponentialBackoff {
    /// Задержка попытки ноль.
    pub initial: Duration,
    /// Верхняя граница для всех задержек, включая попытку ноль.
    pub maximum: Duration,
}
impl Default for ExponentialBackoff {
    fn default() -> Self {
        Self {
            initial: Duration::from_millis(500),
            maximum: Duration::from_secs(30),
        }
    }
}
impl ExponentialBackoff {
    /// Возврат начальной задержки удвоил время `attempt` и ограничился максимумом.
    ///
    /// # Параметры
    ///
    /// - `attempt` — номер шага удвоения задержки, начиная с нуля.
    ///
    /// # Возвращаемое значение
    ///
    /// Начальная задержка, удвоенная для каждого шага и ограниченная максимумом.
    pub fn delay(&self, attempt: u32) -> Duration {
        let factor = 1_u128.checked_shl(attempt).unwrap_or(u128::MAX);
        let nanoseconds = self
            .initial
            .as_nanos()
            .saturating_mul(factor)
            .min(self.maximum.as_nanos());
        // Capping at a Duration guarantees the seconds fit in u64.
        Duration::new(
            (nanoseconds / 1_000_000_000) as u64,
            (nanoseconds % 1_000_000_000) as u32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exponential_delay_continues_growing_past_the_u32_multiplier() {
        let backoff = ExponentialBackoff {
            initial: Duration::from_nanos(1),
            maximum: Duration::from_secs(10),
        };
        assert_eq!(backoff.delay(0), Duration::from_nanos(1));
        assert_eq!(backoff.delay(32), Duration::from_nanos(1_u64 << 32));
        assert_eq!(backoff.delay(33), Duration::from_nanos(1_u64 << 33));
        assert_eq!(backoff.delay(34), backoff.maximum);
        assert_eq!(backoff.delay(u32::MAX), backoff.maximum);
        assert_eq!(
            ExponentialBackoff {
                initial: Duration::ZERO,
                ..backoff
            }
            .delay(u32::MAX),
            Duration::ZERO
        );
    }
}
