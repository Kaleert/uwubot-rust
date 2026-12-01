use serde::{Deserialize, Serialize};
/// Адрес чата по его числовому идентификатору или его публичному имени пользователя.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChatId {
    /// Подписанный номер Telegram chat ID.
    Id(i64),
    /// Общедоступное имя пользователя в формате `@username`.
    Username(String),
}
impl From<i64> for ChatId {
    fn from(id: i64) -> Self {
        Self::Id(id)
    }
}
impl From<String> for ChatId {
    fn from(name: String) -> Self {
        Self::Username(name)
    }
}
impl From<&str> for ChatId {
    fn from(name: &str) -> Self {
        Self::Username(name.into())
    }
}
