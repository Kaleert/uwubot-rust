/// Параллельная доставка в несколько чатов.
pub mod broadcast;
#[cfg(feature = "files")]
/// Поиск и загрузка файлов Telegram.
pub mod files;
#[cfg(feature = "full-api")]
/// Тематические операции и кэширование идентификаторов тем.
pub mod forum;
#[cfg(feature = "full-api")]
pub mod payments;
pub mod system;
