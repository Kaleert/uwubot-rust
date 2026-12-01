use crate::*;
/// Обработайте непревзойденное обновление и необязательно верните типизированный запрос.
pub trait CommandProcessor: Send + Sync + 'static {
    /// Тип запроса Telegram, производимый процессором.
    type Method: crate::api::TelegramMethod + Send + Sync + 'static;
    /// Обрабатывает обновление и необязательно предоставляет запрос на выполнение.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Асинхронный результат с запросом Bot API или `None`, если запрос выполнять не нужно.
    fn process(&self, ctx: Context) -> BoxFuture<Result<Option<Self::Method>>>;
}
impl Nyagram {
    /// Регистрирует процессор в качестве обработчика резервных обновлений.
    ///
    /// # Параметры
    ///
    /// - `processor` — процессор, вызываемый на этом этапе обработки обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с зарегистрированным резервным процессором.
    pub fn processor<P: CommandProcessor>(self, processor: P) -> Self
    where
        <P::Method as crate::api::TelegramMethod>::Response: Send,
    {
        let processor = std::sync::Arc::new(processor);
        self.handler(Handler::fallback(move |ctx| {
            let processor = processor.clone();
            async move {
                processor
                    .process(ctx.clone())
                    .await?
                    .map(Reply)
                    .respond(ctx)
                    .await
            }
        }))
    }
}
