use crate::*;
use tracing::Instrument;
/// Помещает исполнение обработчика в промежуток отслеживания и регистрирует его продолжительность и
/// результат.
pub struct LoggingMiddleware;
impl Middleware for LoggingMiddleware {
    fn handle(&self, ctx: Context, next: Next) -> BoxFuture<Result<()>> {
        let span = tracing::info_span!(
            "nyagram.update",
            update_id = ctx.update.update_id,
            user_id = ctx.user_id().ok(),
            chat_id = ctx.chat_id().ok(),
            command = ctx.command_meta().map(|m| m.path.as_str())
        );
        Box::pin(
            async move {
                let start = std::time::Instant::now();
                let result = next.run(ctx).await;
                tracing::info!(
                    success = result.is_ok(),
                    elapsed_micros = start.elapsed().as_micros() as u64,
                    "handler finished"
                );
                result
            }
            .instrument(span),
        )
    }
}
