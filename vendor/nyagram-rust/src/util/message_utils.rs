use crate::api::Message;
/// Проверяет, сообщает ли сообщение о событии сервиса Telegram.
///
/// # Параметры
///
/// - `message` — сообщение Telegram, к которому относится операция.
///
/// # Возвращаемое значение
///
/// Значение `true`, если содержимое относится к одному из распознаваемых служебных событий.
pub fn is_service_message(message: &Message) -> bool {
    message.is_service_message()
}
