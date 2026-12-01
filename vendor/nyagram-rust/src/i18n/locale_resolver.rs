use crate::Context;

/// Выберите тег языка из текущего обновления.
pub trait LocaleResolver: Send + Sync + 'static {
    /// Возвращает запрашиваемый тег языка или `None` для использования по умолчанию.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Выбранный код локали или `None`, чтобы продолжить поиск по правилам сервиса.
    fn resolve(&self, ctx: &Context) -> Option<String>;
}
impl<F> LocaleResolver for F
where
    F: Fn(&Context) -> Option<String> + Send + Sync + 'static,
{
    fn resolve(&self, ctx: &Context) -> Option<String> {
        self(ctx)
    }
}
/// Выберите языковой код Telegram, связанный с текущим пользователем.
#[derive(Default)]
pub struct TelegramLocaleResolver;
impl LocaleResolver for TelegramLocaleResolver {
    fn resolve(&self, ctx: &Context) -> Option<String> {
        ctx.language_code().map(str::to_owned)
    }
}
