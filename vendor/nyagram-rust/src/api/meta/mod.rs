mod telegram_method;
pub use telegram_method::TelegramMethod;

/// Проверяет, что результат операции Telegram равен true.
///
/// # Параметры
///
/// - `value` — логический результат, возвращённый Telegram.
/// - `method` — метод Bot API, имя которого указывается при ошибке.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())` для ответа `true`. Ответ `false` считается ошибкой.
pub(crate) fn expect_true(value: bool, method: &'static str) -> crate::api::Result<()> {
    if value {
        Ok(())
    } else {
        Err(crate::api::Error::UnexpectedResult(method))
    }
}

pub mod support;

pub(crate) mod input_file;
pub use input_file::{CollectFiles, InputFile};
mod chat_id;
pub use chat_id::ChatId;
mod chat_action;
pub use chat_action::ChatAction;
mod forum_icon_color;
pub use forum_icon_color::ForumIconColor;
mod api_response;
pub use api_response::ApiResponse;
/// Декодирует ответ метода Telegram в ожидаемый тип результата.
///
/// # Параметры
///
/// - `value` — десериализованное JSON-значение ответа.
///
/// # Возвращаемое значение
///
/// Десериализованный результат типа `T`.
pub(crate) fn decode_dto<T: serde::de::DeserializeOwned>(
    value: &impl serde::Serialize,
) -> crate::Result<T> {
    let bytes = serde_json::to_vec(value).map_err(|e| crate::Error::Argument(e.to_string()))?;
    serde_json::from_slice(&bytes).map_err(|e| crate::Error::Argument(e.to_string()))
}

/// Читает дату Telegram как количество секунд с начала эпохи Unix.
///
/// # Возвращаемое значение
///
/// Текущее время в секундах с начала эпохи Unix.
pub(crate) fn unix_seconds() -> i64 {
    let now = std::time::SystemTime::now();
    match now.duration_since(std::time::UNIX_EPOCH) {
        Ok(value) => i64::try_from(value.as_secs()).unwrap_or(i64::MAX),
        Err(value) => -i64::try_from(value.duration().as_secs()).unwrap_or(i64::MAX),
    }
}
