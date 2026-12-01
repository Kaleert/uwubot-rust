use crate::*;
use std::sync::Arc;
/// Функция асинхронной обработки ошибки в контексте обновления.
type Advice = Arc<dyn Fn(Context, &Error) -> Option<BoxFuture<Result<()>>> + Send + Sync>;
/// Заказанные советы сопровождаются стандартной обратной связью с пользователем, когда ни один из них не
/// совпадает.
#[derive(Default)]
pub struct GlobalExceptionHandler {
    /// Зарегистрированные обработчики ошибок в порядке вызова.
    handlers: Vec<Advice>,
}
impl GlobalExceptionHandler {
    /// Создает обработчика со стандартной обратной связью и без пользовательских советов.
    ///
    /// # Возвращаемое значение
    ///
    /// Диспетчер ошибок без зарегистрированных обработчиков.
    pub fn new() -> Self {
        Self::default()
    }
    /// Регистрирует рекомендации по ошибке приложения типа `E`. Запускается первый соответствующий
    /// совет.
    ///
    /// # Параметры
    ///
    /// - `handler` — асинхронная функция, получающая ошибку указанного типа и контекст.
    ///
    /// # Возвращаемое значение
    ///
    /// Диспетчер ошибок с добавленным обработчиком.
    pub fn on<E, F, Fut>(mut self, handler: F) -> Self
    where
        E: std::error::Error + Send + Sync + 'static,
        F: Fn(Context, &E) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<()>> + Send + 'static,
    {
        self.handlers.push(Arc::new(move |ctx, error| {
            let Error::Custom(error) = error else {
                return None;
            };
            error
                .downcast_ref::<E>()
                .map(|error| Box::pin(handler(ctx, error)) as BoxFuture<Result<()>>)
        }));
        self
    }
    /// Рекомендации регистраторов, отобранные предикатом. Консультации оцениваются в порядке регистрации.
    ///
    /// # Параметры
    ///
    /// - `predicate` — предикат, по которому выбирается обработчик ошибки.
    /// - `handler` — асинхронная функция для ошибок, принятых предикатом.
    ///
    /// # Возвращаемое значение
    ///
    /// Диспетчер ошибок с добавленным обработчиком.
    pub fn when<P, F, Fut>(mut self, predicate: P, handler: F) -> Self
    where
        P: Fn(&Error) -> bool + Send + Sync + 'static,
        F: Fn(Context, &Error) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<()>> + Send + 'static,
    {
        self.handlers.push(Arc::new(move |ctx, error| {
            if predicate(error) {
                Some(Box::pin(handler(ctx, error)))
            } else {
                None
            }
        }));
        self
    }
}
impl ErrorHandler for GlobalExceptionHandler {
    fn handle(&self, ctx: Context, error: &Error) -> BoxFuture<Result<()>> {
        for handler in &self.handlers {
            if let Some(result) = handler(ctx.clone(), error) {
                return result;
            }
        }
        DefaultErrorHandler.handle(ctx, error)
    }
}
