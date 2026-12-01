use crate::*;
use std::{fmt, time::Duration};

/// Конфигурирует входящий маршрут webhook, аутентификацию и дедупликацию обновлений.
#[derive(Clone)]
pub struct WebhookConfig {
    /// HTTP-путь, по которому Telegram отправляет обновления.
    pub(crate) path: String,
    /// Ожидаемое значение заголовка X-Telegram-Bot-Api-Secret-Token.
    pub(crate) secret: String,
    /// Максимальный размер тела входящего запроса в байтах.
    pub(crate) max_body_bytes: usize,
    /// Максимальное число завершённых обновлений в кэше.
    pub(crate) cache_capacity: usize,
    /// Время хранения идентификатора успешно обработанного обновления.
    pub(crate) cache_ttl: Duration,
}
impl fmt::Debug for WebhookConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebhookConfig")
            .field("path", &self.path)
            .field("max_body_bytes", &self.max_body_bytes)
            .finish_non_exhaustive()
    }
}
impl WebhookConfig {
    /// Создает маршрут с ограничением корпуса 1 МиБ и 1024-входным пятиминутным кэшем дедупликации.
    ///
    /// # Параметры
    ///
    /// - `path` — HTTP-путь входящего webhook.
    /// - `secret` — секрет, передаваемый Telegram в заголовке webhook.
    ///
    /// # Возвращаемое значение
    ///
    /// Настройки webhook с указанным путём, секретом и ограничениями по умолчанию.
    pub fn new(path: impl Into<String>, secret: impl Into<String>) -> Result<Self> {
        let config = Self {
            path: path.into(),
            secret: secret.into(),
            max_body_bytes: 1024 * 1024,
            cache_capacity: 1024,
            cache_ttl: Duration::from_secs(300),
        };
        config.validate()?;
        Ok(config)
    }
    /// Возвращает абсолютный путь, зарегистрированный в маршрутизаторе HTTP.
    ///
    /// # Возвращаемое значение
    ///
    /// HTTP-путь зарегистрированного обработчика webhook.
    pub fn path(&self) -> &str {
        &self.path
    }
    /// Устанавливает максимальный принятый размер тела запроса в байтах.
    ///
    /// # Параметры
    ///
    /// - `value` — предельный размер тела входящего запроса в байтах.
    ///
    /// # Возвращаемое значение
    ///
    /// Настройки webhook с обновлённым ограничением.
    pub fn max_body_bytes(mut self, value: usize) -> Self {
        self.max_body_bytes = value;
        self
    }
    /// Устанавливает, сколько доставляемых идентификаторов обновления нужно запомнить и как долго.
    ///
    /// # Параметры
    ///
    /// - `capacity` — максимальное число сохранённых идентификаторов завершённых обновлений.
    /// - `ttl` — срок хранения записи после сохранения.
    ///
    /// # Возвращаемое значение
    ///
    /// Настройки webhook с обновлённым ограничением.
    pub fn deduplication(mut self, capacity: usize, ttl: Duration) -> Self {
        self.cache_capacity = capacity;
        self.cache_ttl = ttl;
        self
    }
    /// Проверяет параметры HTTP-маршрута, секрета и дедупликации.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
    /// возвращается как ошибка.
    pub(crate) fn validate(&self) -> Result<()> {
        if !self.path.starts_with('/')
            || self.path.len() > 256
            || !self
                .path
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/_-".contains(c))
        {
            return Err(Error::Configuration("webhook path must be a static absolute path using ASCII letters, digits, /, _ or -".into()));
        }
        if !crate::api::validation::valid_webhook_secret(&self.secret) {
            return Err(Error::Configuration(
                "webhook secret must contain 1-256 ASCII letters, digits, _ or -".into(),
            ));
        }
        if self.max_body_bytes == 0 || self.cache_capacity == 0 || self.cache_ttl.is_zero() {
            return Err(Error::Configuration(
                "webhook body limit, cache capacity and cache TTL must be positive".into(),
            ));
        }
        Ok(())
    }
}
