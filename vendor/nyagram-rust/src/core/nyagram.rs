use crate::api::Bot;
use crate::callback::patterns_overlap;
use crate::core::registry::validate_command;
use crate::dispatcher::DispatcherInner;
use crate::meta::PermissionFn;
use crate::*;
use std::{
    collections::HashSet,
    future::Future,
    sync::{Arc, Mutex},
};
use tokio::sync::Mutex as AsyncMutex;

/// Настраивает бота, маршруты обработчиков и цепочку обработки обновлений.
///
/// Метод [`Self::build`] собирает диспетчер для собственного транспорта.
/// Возможности Cargo `polling` и `webhook` включают встроенные транспорты.
///
/// # Доступность
///
/// Начиная с версии Nyagram 0.1.0.
pub struct Nyagram {
    /// Клиент Telegram для обработчиков по умолчанию.
    pub(crate) bot: Bot,
    /// Обработчики, зарегистрированные приложением.
    handlers: Vec<Handler>,
    /// Необязательный поставщик клиента для отдельного обновления.
    bot_provider: Option<Arc<dyn crate::core::spi::BotProvider>>,
    /// Меню и результаты их построения, проверяемые при сборке приложения.
    menus: Vec<Result<crate::ui::Menu>>,
    /// Общие зависимости приложения.
    state: AppState,
    #[cfg(feature = "i18n")]
    /// Каталоги сообщений и выбор языка.
    locale_service: Arc<crate::i18n::LocaleService>,
    /// Промежуточные обработчики, выполняемые вокруг маршрута.
    middleware: Vec<Arc<dyn Middleware>>,
    /// Перехватчики вокруг обработки всего обновления.
    interceptors: Vec<Arc<dyn crate::core::spi::UpdateInterceptor>>,
    /// Проверка именованных прав доступа.
    permission: Option<PermissionFn>,
    /// Получение уровня доступа пользователя.
    level: Option<crate::security::spi::LevelFn>,
    /// Обработчик ошибок и ответов пользователю.
    error_handler: Arc<dyn ErrorHandler>,
    /// Имя бота для фильтрации адресованных команд.
    username: Option<String>,
    /// Верхний предел числа одновременно обрабатываемых обновлений.
    pub(crate) concurrency: usize,
    #[cfg(any(feature = "polling", feature = "webhook"))]
    /// Включает проверку релиза при старте транспорта.
    check_updates: bool,
    #[cfg(feature = "polling")]
    /// Размер пакета, тайм-аут и настройки повторов polling.
    pub(crate) polling: crate::core::polling::PollingConfig,
    /// Правило выбора ключа последовательного выполнения.
    concurrency_scope: ConcurrencyScope,
    #[cfg(feature = "polling")]
    /// Хранилище последнего принятого идентификатора обновления.
    pub(crate) state_repository: Option<Arc<dyn crate::repository::BotStateRepository>>,
    #[cfg(feature = "fsm")]
    /// Менеджер FSM-сессий и их срок жизни.
    sessions: SessionManager,
}
impl Nyagram {
    /// Создаёт приложение с пустым списком маршрутов.
    ///
    /// # Параметры
    ///
    /// - `bot` — клиент Telegram, который получат обработчики по умолчанию.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения для регистрации маршрутов и настроек.
    pub fn new(bot: Bot) -> Self {
        Self {
            bot,
            handlers: vec![],
            bot_provider: None,
            menus: vec![],
            state: AppState::default(),
            #[cfg(feature = "i18n")]
            locale_service: Arc::new(crate::i18n::LocaleService::default()),
            middleware: vec![],
            interceptors: vec![],
            permission: None,
            level: None,
            error_handler: Arc::new(DefaultErrorHandler),
            username: None,
            concurrency: 32,
            #[cfg(any(feature = "polling", feature = "webhook"))]
            check_updates: true,
            #[cfg(feature = "polling")]
            polling: Default::default(),
            concurrency_scope: ConcurrencyScope::User,
            #[cfg(feature = "polling")]
            state_repository: None,
            #[cfg(feature = "fsm")]
            sessions: SessionManager::default(),
        }
    }
    /// Считывает токен бота от `TELEGRAM_BOT_TOKEN` и строит клиент HTTP по умолчанию.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с клиентом по умолчанию и токеном из окружения.
    pub fn from_env() -> Result<Self> {
        let token = std::env::var("TELEGRAM_BOT_TOKEN")
            .map_err(|_| Error::Configuration("set TELEGRAM_BOT_TOKEN".into()))?;
        Ok(Self::new(Bot::new(token)?))
    }
    /// Управляет фоновой проверкой релизов при запуске polling или webhook.
    ///
    /// По умолчанию проверка включена и выполняется один раз за процесс.
    ///
    /// # Параметры
    ///
    /// - `enabled` — включить фоновую проверку релизов.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с выбранной настройкой проверки.
    #[cfg(any(feature = "polling", feature = "webhook"))]
    pub fn check_updates(mut self, enabled: bool) -> Self {
        self.check_updates = enabled;
        self
    }
    /// Регистрирует фабрику обработчика команды.
    ///
    /// # Параметры
    ///
    /// - `handler` — фабрика обработчика, обычно сгенерированная атрибутом `#[command]`.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn command(mut self, handler: impl FnOnce() -> Handler) -> Self {
        self.handlers.push(handler());
        self
    }
    /// Регистрирует фабрику обработчика нажатий inline-кнопок.
    ///
    /// # Параметры
    ///
    /// - `handler` — фабрика обработчика, обычно сгенерированная атрибутом `#[callback]`.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn callback(self, handler: impl FnOnce() -> Handler) -> Self {
        self.command(handler)
    }
    /// Регистрирует готовый обработчик.
    ///
    /// # Параметры
    ///
    /// - `handler` — обработчик с метаданными маршрута.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn handler(mut self, handler: Handler) -> Self {
        self.handlers.push(handler);
        self
    }
    /// Регистрирует все маршруты контроллера.
    ///
    /// # Параметры
    ///
    /// - `controller` — контроллер, предоставляющий обработчики.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn controller(mut self, controller: impl BotController) -> Self {
        self.handlers.extend(Arc::new(controller).handlers());
        self
    }
    /// Регистрирует меню и его обработчики.
    ///
    /// # Параметры
    ///
    /// - `controller` — контроллер меню с маршрутом и разметкой.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn menu(mut self, controller: impl crate::ui::MenuController) -> Self {
        self.menus.push(controller.menu());
        self.handlers.extend(Arc::new(controller).handlers());
        self
    }
    /// Позволяет выбирать клиента Telegram для каждого обновления.
    ///
    /// # Параметры
    ///
    /// - `provider` — источник клиента для контекста обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn bot_provider(mut self, provider: impl crate::core::spi::BotProvider) -> Self {
        self.bot_provider = Some(Arc::new(provider));
        self
    }
    /// Регистрирует данные приложения с доступом через [`State<T>`] и `Context::state`. Повторная регистрация того же типа заменяет прежнее значение.
    ///
    /// # Параметры
    ///
    /// - `value` — данные, которые будут доступны обработчикам по типу.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn state<T: Send + Sync + 'static>(mut self, value: T) -> Self {
        self.state.insert(value);
        self
    }
    /// Добавляет перехватчик обновлений. Перехватчики вызываются в порядке регистрации.
    ///
    /// # Параметры
    ///
    /// - `value` — перехватчик до или после обработки обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn interceptor(mut self, value: impl crate::core::spi::UpdateInterceptor) -> Self {
        self.interceptors.push(Arc::new(value));
        self
    }
    /// Добавляет промежуточный обработчик. Цепочка вызывается в порядке регистрации.
    ///
    /// # Параметры
    ///
    /// - `value` — промежуточный обработчик команды, события или кнопки.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn middleware(mut self, value: impl Middleware) -> Self {
        self.middleware.push(Arc::new(value));
        self
    }
    /// Устанавливает имя бота для команд вида `/command@bot`.
    ///
    /// # Параметры
    ///
    /// - `value` — имя бота с необязательным префиксом `@`.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn bot_username(mut self, value: impl Into<String>) -> Self {
        self.username = Some(value.into().trim_start_matches('@').to_ascii_lowercase());
        self
    }
    /// Устанавливает параметры long polling. Требует возможность `polling`.
    ///
    /// # Параметры
    ///
    /// - `options` — лимит пакета, время ожидания и задержки повторных попыток.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    #[cfg(feature = "polling")]
    pub fn polling_options(mut self, options: crate::core::polling::PollingConfig) -> Self {
        self.polling = options;
        self
    }
    /// Выбирает, какие обновления должны обрабатываться последовательно.
    ///
    /// # Параметры
    ///
    /// - `scope` — граница последовательной обработки.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn concurrency_scope(mut self, scope: ConcurrencyScope) -> Self {
        self.concurrency_scope = scope;
        self
    }
    /// Ограничивает число одновременно обрабатываемых транспортом обновлений.
    ///
    /// # Параметры
    ///
    /// - `value` — положительный предел числа задач.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn concurrency(mut self, value: usize) -> Self {
        self.concurrency = value;
        self
    }
    /// Регистрирует проверку именованных разрешений.
    ///
    /// # Параметры
    ///
    /// - `f` — асинхронная функция от контекста и имени разрешения.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn permission_checker<F, Fut>(mut self, f: F) -> Self
    where
        F: Fn(Context, String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<bool>> + Send + 'static,
    {
        self.permission = Some(Arc::new(move |ctx, p| Box::pin(f(ctx, p))));
        self
    }
    /// Регистрирует определение числового уровня доступа.
    ///
    /// # Параметры
    ///
    /// - `provider` — асинхронная функция от контекста обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn level_provider<F, Fut>(mut self, provider: F) -> Self
    where
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<i32>> + Send + 'static,
    {
        self.level = Some(Arc::new(move |ctx| Box::pin(provider(ctx))));
        self
    }
    /// Настраивает обработку ошибок фреймворка.
    ///
    /// # Параметры
    ///
    /// - `handler` — обработчик, получающий ошибку и контекст обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    pub fn error_handler(mut self, handler: impl ErrorHandler) -> Self {
        self.error_handler = Arc::new(handler);
        self
    }
    /// Настраивает область ключей сессий. Требует возможность `fsm`.
    ///
    /// # Параметры
    ///
    /// - `scope` — привязка сессии к пользователю или паре пользователь–чат.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    #[cfg(feature = "fsm")]
    pub fn session_scope(mut self, scope: crate::fsm::SessionScope) -> Self {
        self.sessions = self.sessions.with_scope(scope);
        self
    }
    /// Подключает хранилище сессий в памяти с заданным в нём сроком жизни.
    ///
    /// # Параметры
    ///
    /// - `store` — хранилище сессий в памяти.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    #[cfg(feature = "fsm")]
    pub fn sessions(mut self, store: MemorySessions) -> Self {
        let ttl = store.ttl();
        self.sessions = SessionManager::new(store, ttl).with_scope(self.sessions.scope());
        self
    }
    /// Подключает хранилище сессий. Требует возможность `fsm`.
    ///
    /// # Параметры
    ///
    /// - `store` — реализация хранилища сессий.
    /// - `ttl` — срок хранения снимка после записи.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    #[cfg(feature = "fsm")]
    pub fn session_store(mut self, store: impl SessionStore, ttl: std::time::Duration) -> Self {
        self.sessions = SessionManager::new(store, ttl).with_scope(self.sessions.scope());
        self
    }
    /// Подключает локализацию. Требует возможность `i18n`.
    ///
    /// # Параметры
    ///
    /// - `service` — сервис локализации с каталогами переводов.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    #[cfg(feature = "i18n")]
    pub fn i18n(mut self, service: crate::i18n::LocaleService) -> Self {
        self.locale_service = Arc::new(service);
        self
    }
    /// Настраивает сохранение позиции для возобновления polling.
    ///
    /// # Параметры
    ///
    /// - `repository` — хранилище идентификатора последнего принятого обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель приложения с применённой настройкой.
    #[cfg(feature = "polling")]
    pub fn state_repository(
        mut self,
        repository: impl crate::repository::BotStateRepository,
    ) -> Self {
        self.state_repository = Some(Arc::new(repository));
        self
    }
    /// Проверяет конфигурацию и возвращает диспетчер обновлений.
    ///
    /// # Возвращаемое значение
    ///
    /// Диспетчер с маршрутами, зависимостями и настройками приложения.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку конфигурации для недействительных или противоречивых маршрутов и недействительных
    /// настроек транспорта или обработчика.
    pub fn build(self) -> Result<Dispatcher> {
        #[cfg(feature = "polling")]
        self.polling.validate()?;
        if self.concurrency == 0 || self.concurrency > tokio::sync::Semaphore::MAX_PERMITS {
            return Err(Error::Configuration(
                "concurrency must be positive and within the runtime semaphore limit".into(),
            ));
        }
        #[cfg(feature = "fsm")]
        if self.sessions.ttl().is_zero() {
            return Err(Error::Configuration("session TTL must be positive".into()));
        }
        #[cfg(feature = "i18n")]
        self.locale_service.validate()?;
        let mut ui = crate::ui::UIRegistry::default();
        for menu in self.menus {
            ui.register(menu?)?;
        }
        let mut commands = Vec::new();
        let mut seen = HashSet::new();
        let mut callbacks: Vec<(crate::callback::CompiledCallbackPattern, usize)> = Vec::new();
        #[cfg(feature = "fsm")]
        let mut states = Vec::new();
        let mut fallback = false;
        for (id, handler) in self.handlers.iter().enumerate() {
            if handler.execution == ExecutionMode::Concurrent
                && !matches!(handler.route, Route::Command { .. } | Route::Callback(_))
            {
                return Err(Error::Registration(
                    "per-handler execution mode requires a command or callback route".into(),
                ));
            }
            if matches!(handler.route, Route::Fallback) {
                if fallback {
                    return Err(Error::Registration("duplicate fallback handler".into()));
                }
                fallback = true;
            }

            if handler
                .rate_limit
                .is_some_and(|(calls, per)| calls == 0 || per.is_zero())
            {
                return Err(Error::Registration("rate limits must be positive".into()));
            }
            if !handler.permissions.is_empty() && self.permission.is_none() {
                return Err(Error::Registration(
                    "protected handlers require a permission checker".into(),
                ));
            }
            if let Some(level) = handler.level {
                if level.min > level.max {
                    return Err(Error::Registration("minimum level exceeds maximum".into()));
                }
                if self.level.is_none() {
                    return Err(Error::Registration(
                        "level-protected handlers require a level provider".into(),
                    ));
                }
            }
            match &handler.route {
                Route::Event(_) | Route::Fallback => {}
                Route::Invalid(error) => return Err(Error::Registration(error.clone())),
                Route::Command { path, aliases } => {
                    for path in std::iter::once(path).chain(aliases) {
                        validate_command(path)?;
                        if !seen.insert(path.to_lowercase()) {
                            return Err(Error::Registration(format!("duplicate command {path}")));
                        }
                        commands.push((
                            path.split_whitespace()
                                .map(str::to_owned)
                                .collect::<Vec<_>>(),
                            id,
                        ));
                    }
                }
                Route::Callback(pattern) => {
                    let compiled = crate::callback::CompiledCallbackPattern::compile(pattern)?;
                    for (existing, _) in &callbacks {
                        if patterns_overlap(existing, &compiled) {
                            return Err(Error::Registration(format!(
                                "ambiguous callbacks {} and {pattern}",
                                existing.source()
                            )));
                        }
                    }
                    callbacks.push((compiled, id));
                }
                #[cfg(feature = "fsm")]
                Route::State(value) => {
                    if states.iter().any(|(v, _)| v == value) {
                        return Err(Error::Registration("duplicate state handler".into()));
                    }
                    states.push((value.clone(), id));
                }
            }
        }
        commands.sort_by_key(|(parts, _)| std::cmp::Reverse(parts.len()));
        let registry = Arc::new(crate::core::registry::CommandRegistry::from_handlers(
            &self.handlers,
        ));
        Ok(Dispatcher(Arc::new(DispatcherInner {
            #[cfg(any(feature = "polling", feature = "webhook"))]
            check_updates: self.check_updates,
            bot: self.bot,
            bot_provider: self.bot_provider,
            concurrency_scope: self.concurrency_scope,
            ui: Arc::new(ui),
            handlers: self.handlers,
            commands,
            callbacks,
            state: self.state,
            #[cfg(feature = "i18n")]
            locale_service: self.locale_service,
            middleware: Arc::new(self.middleware),
            interceptors: self.interceptors,
            permission: self.permission,
            level: self.level,
            registry,
            error_handler: self.error_handler,
            username: self.username,
            locks: Mutex::default(),
            rates: AsyncMutex::default(),
            #[cfg(feature = "fsm")]
            sessions: self.sessions,
            #[cfg(feature = "fsm")]
            states,
        })))
    }
}
