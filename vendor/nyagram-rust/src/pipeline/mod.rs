//! До и после крючков для выполнения обработчика.

use crate::*;
use std::sync::Arc;
/// Препроцессор может остановить обработчика, вернув ложное, или отклонить его с ошибкой.
pub trait CommandPreProcessor: Send + Sync + 'static {
    /// Бежит перед обработчиком и решает, продолжать ли.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Асинхронный результат, где `true` разрешает выполнение команды, а `false` пропускает её.
    fn process(&self, ctx: Context) -> BoxFuture<Result<bool>>;
}
/// Наблюдает результат обработчика трубопровода.
pub trait CommandPostProcessor: Send + Sync + 'static {
    /// Преднамеренная остановка препроцессора считается успехом.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    /// - `success` — признак успешного выполнения команды.
    ///
    /// # Возвращаемое значение
    ///
    /// Асинхронный результат действий после обработки команды.
    fn process(&self, ctx: Context, success: bool) -> BoxFuture<Result<()>>;
}
/// Промежуточное ПО, которое запускает препроцессоры в порядке и постпроцессоры в обратном порядке.
///
/// Постпроцессоры запускаются после остановки или ошибки. Ошибка обработки имеет приоритет над ошибками,
/// сообщаемыми постпроцессорами.
#[derive(Default, Clone)]
pub struct CommandPipeline {
    /// Обработчики, выполняемые перед командой.
    before: Vec<Arc<dyn CommandPreProcessor>>,
    /// Обработчики, выполняемые после команды.
    after: Vec<Arc<dyn CommandPostProcessor>>,
}
impl CommandPipeline {
    /// Создает пустой трубопровод. Зарегистрируйте его с помощью [`Nyagram::middleware`].
    ///
    /// # Возвращаемое значение
    ///
    /// Пустая цепочка обработки команд.
    pub fn new() -> Self {
        Self::default()
    }
    /// Добавляет крючок, чтобы бежать перед обработчиком.
    ///
    /// # Параметры
    ///
    /// - `processor` — процессор, вызываемый на этом этапе обработки обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Цепочка обработки команд с добавленным процессором.
    pub fn before(mut self, processor: impl CommandPreProcessor) -> Self {
        self.before.push(Arc::new(processor));
        self
    }
    /// Добавляет крючок для запуска, когда трубопровод заканчивается.
    ///
    /// # Параметры
    ///
    /// - `processor` — процессор, вызываемый на этом этапе обработки обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Цепочка обработки команд с добавленным процессором.
    pub fn after(mut self, processor: impl CommandPostProcessor) -> Self {
        self.after.push(Arc::new(processor));
        self
    }
}
impl Middleware for CommandPipeline {
    fn handle(&self, ctx: Context, next: Next) -> BoxFuture<Result<()>> {
        let pipeline = self.clone();
        Box::pin(async move {
            let result = crate::util::catch_user_panic(async {
                for processor in &pipeline.before {
                    if !processor.process(ctx.clone()).await? {
                        return Ok(());
                    }
                }
                next.run(ctx.clone()).await
            })
            .await;
            let mut post_error = None;
            for processor in pipeline.after.iter().rev() {
                if let Err(error) = crate::util::catch_user_panic(async {
                    processor.process(ctx.clone(), result.is_ok()).await
                })
                .await
                {
                    if post_error.is_none() {
                        post_error = Some(error);
                    }
                }
            }
            match result {
                Err(error) => Err(error),
                Ok(()) => post_error.map_or(Ok(()), Err),
            }
        })
    }
}
