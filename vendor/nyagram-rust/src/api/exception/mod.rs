/// О сбоях сообщил клиент Bot API.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Метод возвращался ложным, когда требовалось положительное подтверждение.
    #[error("Telegram method {0} returned false instead of success")]
    UnexpectedResult(&'static str),
    /// Транспортировка запроса или ответа HTTP не удалась.
    #[error("HTTP transport: {0}")]
    Transport(#[source] reqwest::Error),
    /// Telegram возвращает ошибку структурированного API.
    #[error("Telegram API error {code}: {description}")]
    Telegram {
        /// Численный код из ответа Telegram.
        code: i64,
        /// Человеческое объяснение предоставлено Telegram.
        description: String,
        /// Задержка в считанные секунды перед попыткой повторного использования, если она предоставлена.
        retry_after: Option<u64>,
        /// Замена чат-идентификатора после миграции, если он предоставлен.
        migrate_to_chat_id: Option<i64>,
    },
    /// Ответ не может быть декодирован в ожидаемую форму.
    #[error("invalid Telegram response: {0}")]
    Decode(#[from] serde_json::Error),
    /// Недействительные настройки клиента или параметры запроса.
    #[error("invalid client configuration: {0}")]
    Configuration(String),
    /// Ошибка HTTP без декодируемого конверта ошибок Telegram.
    #[error("HTTP status {0} without a valid Telegram response")]
    Http(u16),
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        // Telegram URLs contain the secret token. Never retain them in errors.
        Self::Transport(error.without_url())
    }
}
