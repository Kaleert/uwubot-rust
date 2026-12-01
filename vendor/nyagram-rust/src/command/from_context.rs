use crate::*;

/// Извлеките конкретные значения приложения, прежде чем вызывать обработчика. Будущее владеет своим
/// контекстом, поэтому оно может безопасно ждать вызовов службы.
pub trait FromContext: Sized + Send + 'static {
    /// Извлекает значение с использованием текущего состояния обновления и приложения.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Асинхронный результат извлечения значения указанного типа из контекста.
    fn from_context(ctx: Context) -> BoxFuture<Result<Self>>;
}
impl FromContext for Context {
    fn from_context(ctx: Context) -> BoxFuture<Result<Self>> {
        Box::pin(async move { Ok(ctx) })
    }
}
impl<T: Send + Sync + 'static> FromContext for State<T> {
    fn from_context(ctx: Context) -> BoxFuture<Result<Self>> {
        Box::pin(async move { ctx.state() })
    }
}
#[cfg(feature = "fsm")]
impl<T: 'static> FromContext for Session<T> {
    fn from_context(ctx: Context) -> BoxFuture<Result<Self>> {
        Box::pin(async move { ctx.session() })
    }
}
impl FromContext for crate::api::User {
    fn from_context(ctx: Context) -> BoxFuture<Result<Self>> {
        Box::pin(async move { ctx.telegram_user() })
    }
}
impl FromContext for crate::api::Message {
    fn from_context(ctx: Context) -> BoxFuture<Result<Self>> {
        Box::pin(async move {
            ctx.message()
                .cloned()
                .ok_or(Error::MissingContext("message"))
        })
    }
}
impl FromContext for crate::api::Update {
    fn from_context(ctx: Context) -> BoxFuture<Result<Self>> {
        Box::pin(async move { Ok((*ctx.update).clone()) })
    }
}
impl FromContext for std::sync::Arc<crate::api::Update> {
    fn from_context(ctx: Context) -> BoxFuture<Result<Self>> {
        Box::pin(async move { Ok(ctx.update) })
    }
}
impl<T: FromContext> FromContext for Option<T> {
    fn from_context(ctx: Context) -> BoxFuture<Result<Self>> {
        Box::pin(async move {
            match T::from_context(ctx).await {
                Ok(value) => Ok(Some(value)),
                Err(Error::MissingContext(_) | Error::MissingState(_)) => Ok(None),
                Err(error) => Err(error),
            }
        })
    }
}
