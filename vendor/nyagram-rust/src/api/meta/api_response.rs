use crate::api::objects::ResponseParameters;
use serde::{Deserialize, Serialize};
/// Конверт ответа Telegram перед преобразованием в типизированный результат клиента.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    /// Будет ли Telegram сообщать о запросе как об успешном.
    pub ok: bool,
    /// Метод-специфический результат на успех.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<T>,
    /// Код ошибки Telegram, когда поставляется.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<i64>,
    /// Человеческое описание ошибки Telegram, когда поставляется.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Дополнительные данные об ошибках, такие как задержка повторного запуска или идентификатор миграции
    /// чата.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameters: Option<ResponseParameters>,
}
