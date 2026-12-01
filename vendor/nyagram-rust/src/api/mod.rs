//! Одна публичная модель Telegram DTO, расположенная в категориях в стиле Java.
/// Ошибки, допущенные клиентом Bot API.
pub mod exception;
/// Общие черты запроса, обработка файлов и типы проводов.
pub mod meta;
pub mod methods;
pub mod objects;
pub mod validation;
pub use crate::client::{self, proxy, retry, Bot, BotBuilder};
pub use exception::Error;
pub use meta::support;
pub use meta::support::*;
pub use meta::{
    ApiResponse, ChatAction, ChatId, CollectFiles, ForumIconColor, InputFile, TelegramMethod,
};
pub use objects::{
    CallbackQuery, Chat, CopyTextButton, InlineKeyboardButton, InlineKeyboardMarkup, Message,
    ResponseParameters, Update, User, WebhookInfo,
};
/// Тип результата возвращался операциями Bot API.
pub type Result<T> = std::result::Result<T, Error>;
