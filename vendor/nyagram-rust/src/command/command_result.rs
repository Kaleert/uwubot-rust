use crate::*;
/// Декларативный ответ, соответствующий командному результату Java без отражения.
#[derive(Debug, Clone, Default)]
pub enum CommandResult {
    /// Заполняет обработчик без отправки сообщения.
    #[default]
    NoResponse,
    /// Отправляет предоставленный текст успеха в качестве ответа в чате.
    Success(String),
    /// Отправляет отправленный текст ошибки в качестве ответа в чате.
    Error(String),
}
impl CommandResult {
    /// Создает ответ с успешным текстом.
    ///
    /// # Параметры
    ///
    /// - `text` — сообщение об успешном выполнении команды.
    ///
    /// # Возвращаемое значение
    ///
    /// Результат выполнения с текстом успешного ответа.
    pub fn success(text: impl Into<String>) -> Self {
        Self::Success(text.into())
    }
    /// Создает ответ на текст ошибки при обычном заполнении обработчика.
    ///
    /// # Параметры
    ///
    /// - `text` — сообщение об ошибке для пользователя.
    ///
    /// # Возвращаемое значение
    ///
    /// Результат выполнения с текстом ошибки для пользователя.
    pub fn error(text: impl Into<String>) -> Self {
        Self::Error(text.into())
    }
    /// Создает результат, который не дает ответа.
    ///
    /// # Возвращаемое значение
    ///
    /// Результат выполнения без отправки сообщения.
    pub fn no_response() -> Self {
        Self::NoResponse
    }
}
/// Преобразует значение возврата обработчика в ответ на текущее обновление.
pub trait IntoResponse: Send + 'static {
    /// Производит асинхронную работу, необходимую для отправки ответа.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Задача отправки ответа. Успешное завершение означает, что требуемый ответ обработан.
    fn respond(self, ctx: Context) -> BoxFuture<Result<()>>;
}
impl IntoResponse for () {
    fn respond(self, _: Context) -> BoxFuture<Result<()>> {
        Box::pin(async { Ok(()) })
    }
}
impl IntoResponse for String {
    fn respond(self, ctx: Context) -> BoxFuture<Result<()>> {
        Box::pin(async move {
            ctx.reply(self).await?;
            Ok(())
        })
    }
}
impl IntoResponse for &'static str {
    fn respond(self, ctx: Context) -> BoxFuture<Result<()>> {
        self.to_owned().respond(ctx)
    }
}
impl IntoResponse for CommandResult {
    fn respond(self, ctx: Context) -> BoxFuture<Result<()>> {
        match self {
            Self::NoResponse => ().respond(ctx),
            Self::Success(text) | Self::Error(text) => text.respond(ctx),
        }
    }
}
impl<T: IntoResponse> IntoResponse for Result<T> {
    fn respond(self, ctx: Context) -> BoxFuture<Result<()>> {
        Box::pin(async move { self?.respond(ctx).await })
    }
}
/// Верните типизированный метод API из макрособработчика для автоматического выполнения.
pub struct Reply<M>(
    /// Запрос выполнен, чтобы отправить ответ.
    pub M,
);
impl<M: crate::api::TelegramMethod + Send + Sync + 'static> IntoResponse for Reply<M>
where
    M::Response: Send,
{
    fn respond(self, ctx: Context) -> BoxFuture<Result<()>> {
        Box::pin(async move {
            ctx.bot.execute(self.0).await?;
            Ok(())
        })
    }
}
impl<T: IntoResponse> IntoResponse for Option<T> {
    fn respond(self, ctx: Context) -> BoxFuture<Result<()>> {
        match self {
            Some(value) => value.respond(ctx),
            None => ().respond(ctx),
        }
    }
}
