use crate::*;
/// Несколько независимых ботов в одном времени выполнения Tokio. Каждое приложение хранит в секрете
/// собственный диспетчер, политику доступа, FSM и webhook.
#[derive(Default)]
pub struct MultiBot {
    /// Зарегистрированные приложения ботов.
    bots: Vec<(String, Nyagram)>,
}
impl MultiBot {
    /// Создает пустое мультибот-приложение.
    ///
    /// # Возвращаемое значение
    ///
    /// Пустое приложение, к которому можно добавлять ботов.
    pub fn new() -> Self {
        Self::default()
    }
    /// Регистрирует бота под отдельным идентификатором ASCII.
    ///
    /// # Параметры
    ///
    /// - `id` — уникальный ASCII-идентификатор бота.
    /// - `application` — построитель регистрируемого экземпляра Nyagram.
    ///
    /// # Возвращаемое значение
    ///
    /// Приложение с добавленным ботом под указанным идентификатором.
    pub fn bot(mut self, id: impl Into<String>, application: Nyagram) -> Result<Self> {
        let id = id.into();
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
            || self.bots.iter().any(|(existing, _)| existing == &id)
        {
            return Err(Error::Configuration("invalid or duplicate bot ID".into()));
        }
        self.bots.push((id, application));
        Ok(self)
    }
    /// Создает общий маршрутизатор с отдельным путем веб-хука для каждого бота.
    ///
    /// # Параметры
    ///
    /// - `configure` — функция, формирующая настройки webhook для каждого идентификатора бота.
    ///
    /// # Возвращаемое значение
    ///
    /// Общий маршрутизатор с настроенными путями для зарегистрированных ботов.
    #[cfg(feature = "webhook")]
    pub fn webhook_router(
        self,
        mut configure: impl FnMut(&str) -> Result<crate::webhook::WebhookConfig>,
    ) -> Result<axum::Router> {
        if self.bots.is_empty() {
            return Err(Error::Configuration("no bots registered".into()));
        }
        let mut paths = std::collections::HashSet::new();
        let mut router = axum::Router::new();
        for (id, app) in self.bots {
            let config = configure(&id)?;
            if !paths.insert(config.path().to_owned()) {
                return Err(Error::Configuration("duplicate bot webhook path".into()));
            }
            router = router.merge(app.webhook_router(config)?);
        }
        Ok(router)
    }
    /// Обновления опросов для каждого зарегистрированного бота до отключения или фатальной ошибки бота.
    ///
    /// # Параметры
    ///
    /// - `shutdown` — задача, завершение которой сигнализирует об остановке.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после штатной остановки опроса всех ботов.
    #[cfg(feature = "polling")]
    pub async fn run_until(self, shutdown: impl std::future::Future<Output = ()>) -> Result<()> {
        if self.bots.is_empty() {
            return Err(Error::Configuration("no bots registered".into()));
        }
        // Validate every application before any bot starts making requests.
        let applications: Result<Vec<_>> = self
            .bots
            .into_iter()
            .map(|(id, app)| {
                let concurrency = app.concurrency;
                let polling = app.polling.clone();
                let repository = app.state_repository.clone();
                let bot = app.bot.clone();
                Ok((id, app.build()?, bot, concurrency, repository, polling))
            })
            .collect();
        let (stop, receiver) = tokio::sync::watch::channel(false);
        let mut tasks = tokio::task::JoinSet::new();
        for (id, dispatcher, bot, concurrency, repository, polling) in applications? {
            let mut receiver = receiver.clone();
            tasks.spawn(async move {
                let result = dispatcher
                    .poll(bot, concurrency, repository, polling, async move {
                        while !*receiver.borrow() {
                            if receiver.changed().await.is_err() {
                                break;
                            }
                        }
                    })
                    .await;
                (id, result)
            });
        }
        tokio::pin!(shutdown);
        let mut failure = None;
        loop {
            tokio::select! {_=&mut shutdown=>{break;},result=tasks.join_next()=>{match result{Some(Ok((id,Err(error))))=>{tracing::error!(bot_id=id,%error,"bot stopped");failure=Some(error);break;},Some(Err(error))=>{failure=Some(Error::Task(error.to_string()));break;},Some(Ok(_))=>{},None=>break}}}
        }
        let _ = stop.send(true);
        while let Some(result) = tasks.join_next().await {
            match result {
                Ok((_, Err(error))) if failure.is_none() => failure = Some(error),
                Err(error) if failure.is_none() => failure = Some(Error::Task(error.to_string())),
                _ => {}
            }
        }
        failure.map_or(Ok(()), Err)
    }
}

/// Обратные процессоры для обновлений без соответствующего маршрута.
pub mod processor;
