//! Долгие выборы и повторные настройки.

use crate::*;
/// Варианты получения пакетов обновлений Telegram.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PollingConfig {
    /// Сколько секунд Telegram может ждать обновлений. Zero запрашивает короткий опрос.
    pub timeout_seconds: u32,
    /// Максимальное количество обновлений за ответ, от 1 до 100.
    pub batch_limit: u8,
    /// Первоначальная задержка в секундах должна быть положительной.
    pub retry_delay_seconds: u64,
    /// Разрешение на экспоненциальное отступление должно быть, по крайней мере, начальной задержкой.
    pub max_backoff_seconds: u64,
}
impl Default for PollingConfig {
    fn default() -> Self {
        Self {
            timeout_seconds: 30,
            batch_limit: 100,
            retry_delay_seconds: 1,
            max_backoff_seconds: 30,
        }
    }
}
impl PollingConfig {
    /// Проверяет размер партии и настройки повторного использования перед началом опроса.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
    /// возвращается как ошибка.
    pub fn validate(&self) -> Result<()> {
        if !(1..=100).contains(&self.batch_limit) {
            return Err(Error::Configuration(
                "polling batch_limit must be 1 to 100".into(),
            ));
        }
        if self.retry_delay_seconds == 0 {
            return Err(Error::Configuration(
                "polling retry_delay_seconds must be positive".into(),
            ));
        }
        if self.max_backoff_seconds < self.retry_delay_seconds {
            return Err(Error::Configuration(
                "polling max_backoff_seconds must be at least retry_delay_seconds".into(),
            ));
        }
        Ok(())
    }
}
