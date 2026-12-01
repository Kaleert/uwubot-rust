mod nyagram;
/// Метаданные и поиск зарегистрированных обработчиков.
pub mod registry;
pub use nyagram::Nyagram;
pub mod spi;
#[cfg(any(feature = "polling", feature = "webhook"))]
pub(crate) mod update_checker;
#[cfg(feature = "polling")]
mod update_processor;

#[cfg(feature = "polling")]
pub mod polling;
