use crate::api::{methods::GetUpdates, Error as ApiError};
use crate::*;
use std::{future::Future, time::Duration};
use tokio::task::JoinSet;

impl Nyagram {
    /// Долгий опрос с отключением Ctrl-C. Обработчики в полете истощаются перед возвращением.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после штатного завершения опроса Telegram.
    pub async fn run(self) -> Result<()> {
        self.run_until(async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                tracing::error!(%error, "cannot listen for Ctrl-C");
            }
        })
        .await
    }
    /// Получает обновления в режиме long polling до сигнала остановки.
    ///
    /// # Параметры
    ///
    /// - `shutdown` — задача, завершение которой прекращает приём новых обновлений.
    ///
    /// # Возвращаемое значение
    ///
    /// `Ok(())` после завершения обработки уже принятых обновлений.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку конфигурации, хранилища позиции или Telegram, если
    /// дальнейший опрос невозможен.
    pub async fn run_until(self, shutdown: impl Future<Output = ()>) -> Result<()> {
        let concurrency = self.concurrency;
        let polling = self.polling.clone();
        let repository = self.state_repository.clone();
        let bot = self.bot.clone();
        // Validate registration before making network requests.
        self.build()?
            .poll(bot, concurrency, repository, polling, shutdown)
            .await
    }
}
impl Dispatcher {
    /// Получает обновления через getUpdates и ждёт завершения принятых задач при остановке.
    ///
    /// # Параметры
    ///
    /// - `bot` — клиент Telegram, через который выполняется опрос.
    /// - `concurrency` — предельное число одновременно обрабатываемых обновлений.
    /// - `repository` — необязательное хранилище позиции между запусками.
    /// - `polling` — ограничения размера пакета, ожидания и повторных попыток.
    /// - `shutdown` — сигнал перехода к завершению принятых задач.
    ///
    /// # Возвращаемое значение
    ///
    /// `Ok(())` после штатного завершения опроса.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку, если запуск или продолжение опроса невозможны.
    pub(crate) async fn poll(
        mut self,
        bot: crate::api::Bot,
        concurrency: usize,
        repository: Option<std::sync::Arc<dyn crate::repository::BotStateRepository>>,
        polling: crate::core::polling::PollingConfig,
        shutdown: impl Future<Output = ()>,
    ) -> Result<()> {
        if self.0.check_updates {
            super::update_checker::start();
        }
        tokio::pin!(shutdown);
        if self.username_unset() {
            let me =
                tokio::select! { _ = &mut shutdown => return Ok(()), me = bot.get_me() => me? };
            self.set_username(me.username)?;
        }
        let mut request = GetUpdates::new()
            .allowed_updates(self.allowed_updates())
            .timeout(polling.timeout_seconds)
            .limit(polling.batch_limit);
        if let Some(repository) = &repository {
            if let Some(last) = repository.load().await? {
                request.offset = Some(
                    last.checked_add(1)
                        .ok_or_else(|| Error::Configuration("stored update ID overflow".into()))?,
                );
            }
        }
        let mut tasks = JoinSet::new();
        let mut backoff = polling.retry_delay_seconds;
        let mut fatal = None;
        'poll: loop {
            while let Some(result) = tasks.try_join_next() {
                report(result);
            }
            let updates = tokio::select! {
                _ = &mut shutdown => break,
                result = bot.execute(request.clone()) => match result {
                    Ok(updates) => { backoff = polling.retry_delay_seconds; updates },
                    Err(error) => {
                        if matches!(
                            error,
                            ApiError::Telegram { code: 400 | 401 | 403 | 404 | 409, .. }
                                | ApiError::Http(400 | 401 | 403 | 404 | 409)
                        ) {
                            fatal = Some(Error::Api(error));
                            break;
                        }
                        let wait = match &error { ApiError::Telegram { retry_after: Some(seconds), .. } => *seconds, _ => backoff };
                        tracing::warn!(%error, retry_seconds = wait, "polling failed");
                        tokio::select! { _ = &mut shutdown => break, _ = tokio::time::sleep(Duration::from_secs(wait.max(1))) => {} }
                        backoff = backoff.saturating_mul(2).min(polling.max_backoff_seconds); continue;
                    }
                }
            };
            for update in updates {
                while tasks.len() >= concurrency {
                    tokio::select! { _ = &mut shutdown => break 'poll, result = tasks.join_next() => { if let Some(result) = result { report(result); } } }
                }
                let update_id = update.update_id;
                let Some(next_offset) = update.update_id.checked_add(1) else {
                    fatal = Some(Error::Configuration("update_id overflow".into()));
                    break 'poll;
                };
                let prepared = tokio::select! { _ = &mut shutdown => break 'poll, prepared = self.prepare(update) => prepared };
                let dispatcher = self.clone();
                tasks.spawn(
                    async move { dispatcher.dispatch_prepared_with_feedback(prepared).await },
                );
                if let Some(repository) = &repository {
                    if let Err(error) = repository.save(update_id).await {
                        fatal = Some(error);
                        break 'poll;
                    }
                }
                request.offset = Some(request.offset.unwrap_or(next_offset).max(next_offset));
            }
        }
        while let Some(result) = tasks.join_next().await {
            report(result);
        }
        if let Some(error) = fatal {
            Err(error)
        } else {
            Ok(())
        }
    }
}
/// Регистрирует ошибки задач, завершивших обработку обновлений.
///
/// # Параметры
///
/// - `result` — результат завершившейся задачи.
fn report(result: std::result::Result<Result<bool>, tokio::task::JoinError>) {
    match result {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => tracing::error!(%error, "update handler failed"),
        Err(error) => tracing::error!(%error, "update handler panicked"),
    }
}
