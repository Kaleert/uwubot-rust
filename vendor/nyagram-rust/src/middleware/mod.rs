//! Расширяемые обертки вокруг обработчиков маршрутов.

use crate::meta::HandlerFn;
use crate::*;
use std::sync::Arc;
/// Оберните остальную часть трубопровода. Позвоните `next.run(ctx).await`, чтобы продолжить.
pub trait Middleware: Send + Sync + 'static {
    /// Обрабатывает обновление и необязательно вызывает продолжение.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    /// - `next` — продолжение цепочки до конечного обработчика.
    ///
    /// # Возвращаемое значение
    ///
    /// Асинхронный результат своей обработки обновления и вызванного продолжения, если оно было
    /// запущено.
    fn handle(&self, ctx: Context, next: Next) -> BoxFuture<Result<()>>;
}
/// Владеет продолжением цепочки промежуточного ПО.
pub struct Next {
    /// Промежуточные обработчики в порядке вызова.
    pub(crate) middleware: Arc<Vec<Arc<dyn Middleware>>>,
    /// Индекс следующего промежуточного обработчика.
    pub(crate) index: usize,
    /// Конечный обработчик, который вызывается после всей цепочки.
    pub(crate) handler: HandlerFn,
}
impl Next {
    /// Запускает следующее промежуточное ПО или вызывает выбранный обработчик.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Асинхронный результат следующего middleware или конечного обработчика.
    pub fn run(mut self, ctx: Context) -> BoxFuture<Result<()>> {
        if let Some(middleware) = self.middleware.get(self.index).cloned() {
            self.index += 1;
            middleware.handle(ctx, self)
        } else {
            (self.handler)(ctx)
        }
    }
}

mod logging;
pub use logging::LoggingMiddleware;
mod routed;
pub use routed::RoutedMiddleware;
