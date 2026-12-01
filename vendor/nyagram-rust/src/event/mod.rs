mod event_type;
pub use event_type::EventType;

use crate::*;
/// Данные текущего события Telegram, декодированные в тип `T`.
pub struct Event<T>(
    /// Данные текущего события после декодирования.
    pub T,
);
impl<T: serde::de::DeserializeOwned + Send + 'static> FromContext for Event<T> {
    fn from_context(ctx: Context) -> BoxFuture<Result<Self>> {
        Box::pin(async move { Ok(Self(ctx.event_data()?)) })
    }
}
