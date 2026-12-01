//! Маршрутизация обновлений, проверка доступа и выполнение обработчиков.

use crate::api::{Bot, Update};
use crate::callback::match_callback;
use crate::meta::PermissionFn;
use crate::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
/// Ключ блокировки, выбранный по чату или пользователю.
type Key = (Option<i64>, Option<i64>, Option<i64>);
/// Ограничители частоты, разделённые по обработчику, пользователю и чату.
type RateBuckets = HashMap<(usize, Option<i64>, Option<i64>), RateBucket>;
/// Состояние ограничения частоты вызовов для одного ключа.
pub(crate) struct RateBucket {
    /// Интервал, за который восстанавливается запас вызовов.
    period: Duration,
    /// Момент последнего пересчёта запаса.
    updated: Instant,
    /// Доступный запас вызовов с учётом дробного пополнения.
    tokens: f64,
}
/// Направляет обновления Telegram в зарегистрированные обработчики.
///
/// Создаётся методом [`Nyagram::build`]. Клоны используют общие маршруты,
/// данные приложения и ограничения частоты.
///
/// # Доступность
///
/// Начиная с версии Nyagram 0.1.0.
#[derive(Clone)]
pub struct Dispatcher(
    /// Общее состояние, на которое ссылаются клоны диспетчера.
    pub(crate) Arc<DispatcherInner>,
);
/// Общая конфигурация и изменяемое состояние клонов диспетчера.
pub(crate) struct DispatcherInner {
    #[cfg(any(feature = "polling", feature = "webhook"))]
    /// Включает фоновую проверку релиза при запуске транспорта.
    pub(crate) check_updates: bool,
    /// Клиент Telegram, используемый по умолчанию.
    pub(crate) bot: Bot,
    /// Необязательный источник клиента для конкретного обновления.
    pub(crate) bot_provider: Option<Arc<dyn crate::core::spi::BotProvider>>,
    /// Граница последовательной обработки обновлений.
    pub(crate) concurrency_scope: ConcurrencyScope,
    /// Меню приложения, доступные из контекста обработчика.
    pub(crate) ui: Arc<crate::ui::UIRegistry>,
    /// Обработчики в порядке регистрации. Маршруты ссылаются на их индексы.
    pub(crate) handlers: Vec<Handler>,
    /// Команды и псевдонимы с индексами обработчиков. Длинные пути проверяются первыми.
    pub(crate) commands: Vec<(Vec<String>, usize)>,
    /// Скомпилированные шаблоны callback и индексы обработчиков.
    pub(crate) callbacks: Vec<(crate::callback::CompiledCallbackPattern, usize)>,
    /// Зависимости, зарегистрированные приложением.
    pub(crate) state: AppState,
    #[cfg(feature = "i18n")]
    /// Каталоги переводов и выбор языка ответа.
    pub(crate) locale_service: Arc<crate::i18n::LocaleService>,
    /// Промежуточные обработчики, выполняемые вокруг вызова маршрута.
    pub(crate) middleware: Arc<Vec<Arc<dyn Middleware>>>,
    /// Перехватчики до и после обработки всего обновления.
    pub(crate) interceptors: Vec<Arc<dyn crate::core::spi::UpdateInterceptor>>,
    /// Функция проверки именованных прав.
    pub(crate) permission: Option<PermissionFn>,
    /// Функция получения уровня доступа пользователя.
    pub(crate) level: Option<crate::security::spi::LevelFn>,
    /// Метаданные зарегистрированных команд для справки и проверок.
    pub(crate) registry: Arc<crate::core::registry::CommandRegistry>,
    /// Обработчик ошибок, формирующий обратную связь.
    pub(crate) error_handler: Arc<dyn ErrorHandler>,
    /// Имя бота в нижнем регистре для адресованных ему команд.
    pub(crate) username: Option<String>,
    /// Слабые ссылки на блокировки последовательной обработки.
    pub(crate) locks: Mutex<HashMap<Key, Weak<AsyncMutex<()>>>>,
    /// Состояние ограничителей частоты вызовов.
    pub(crate) rates: AsyncMutex<RateBuckets>,
    #[cfg(feature = "fsm")]
    /// Хранилище и область ключей FSM-сессий.
    pub(crate) sessions: SessionManager,
    #[cfg(feature = "fsm")]
    /// Сериализованные состояния FSM и индексы их обработчиков.
    pub(crate) states: Vec<(serde_json::Value, usize)>,
}
/// Обновление с собранным контекстом и удерживаемой блокировкой.
pub(crate) struct Prepared {
    /// Контекст, передаваемый перехватчикам и обработчику.
    ctx: Context,
    /// Блокировка сохраняется до завершения обработки обновления.
    _guard: Option<OwnedMutexGuard<()>>,
}
impl Dispatcher {
    /// Проверяет, нужно ли узнать имя бота у Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true`, если имя бота ещё не установлено.
    #[cfg(any(feature = "polling", feature = "webhook"))]
    pub(crate) fn username_unset(&self) -> bool {
        self.0.username.is_none()
    }
    /// Устанавливает имя бота до раздачи клонов диспетчера.
    ///
    /// # Параметры
    ///
    /// - `username` — имя бота без `@` или `None`.
    ///
    /// # Errors
    ///
    /// Если диспетчер уже разделяется между задачами, изменение отклоняется.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после сохранения имени. Если состояние уже разделяется с клонами,
    /// возвращает ошибку.
    #[cfg(any(feature = "polling", feature = "webhook"))]
    pub(crate) fn set_username(&mut self, username: Option<String>) -> Result<()> {
        let inner = Arc::get_mut(&mut self.0)
            .ok_or_else(|| Error::Configuration("dispatcher already shared".into()))?;
        inner.username = username.map(|u| u.to_ascii_lowercase());
        Ok(())
    }
    /// Обрабатывает одно обновление через настроенную цепочку.
    ///
    /// Для автоматического ответа пользователю при ошибке используйте
    /// [`Self::dispatch_with_feedback`].
    ///
    /// # Параметры
    ///
    /// - `update` — обновление Telegram, полученное через любой транспорт.
    ///
    /// # Возвращаемое значение
    ///
    /// `true`, если обновление обработано, и `false`, если маршрут отсутствует
    /// или перехватчик остановил обработку.
    ///
    /// # Errors
    ///
    /// Возвращает первичную ошибку маршрута, обработчика или цепочки middleware.
    ///
    /// # Примеры
    ///
    /// ```
    /// use nyagram::prelude::*;
    ///
    /// # async fn example() -> Result<()> {
    /// let dispatcher = Nyagram::new(Bot::new("1:test")?).build()?;
    /// assert!(!dispatcher.dispatch(Update::new(42)).await?);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn dispatch(&self, update: Update) -> Result<bool> {
        self.dispatch_prepared(self.prepare(update).await).await
    }
    /// Обрабатывает обновление и запускает настроенный обработчик ошибок.
    ///
    /// # Параметры
    ///
    /// - `update` — обновление Telegram, которое нужно обработать.
    ///
    /// # Возвращаемое значение
    ///
    /// `true`, если обновление обработано, и `false`, если маршрута нет
    /// или перехватчик остановил обработку.
    ///
    /// # Errors
    ///
    /// Возвращает исходную ошибку обработки. Ошибка отправки уведомления
    /// записывается в журнал.
    pub async fn dispatch_with_feedback(&self, update: Update) -> Result<bool> {
        self.dispatch_prepared_with_feedback(self.prepare(update).await)
            .await
    }
    /// Собирает контекст и при необходимости занимает блокировку маршрута.
    ///
    /// # Параметры
    ///
    /// - `update` — входящее обновление Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Контекст и блокировка, которую нужно удерживать до конца обработки.
    pub(crate) async fn prepare(&self, update: Update) -> Prepared {
        static EMPTY_ARGUMENTS: std::sync::OnceLock<Arc<[String]>> = std::sync::OnceLock::new();
        static EMPTY_VARIABLES: std::sync::OnceLock<Arc<HashMap<String, String>>> =
            std::sync::OnceLock::new();
        let ctx = Context {
            bot: self.0.bot_provider.as_ref().map_or_else(
                || self.0.bot.clone(),
                |provider| provider.bot(&update, &self.0.bot),
            ),
            ui: self.0.ui.clone(),
            update: Arc::new(update),
            state: self.0.state.clone(),
            #[cfg(feature = "i18n")]
            locale_service: self.0.locale_service.clone(),
            arguments: EMPTY_ARGUMENTS.get_or_init(|| Arc::from([])).clone(),
            variables: EMPTY_VARIABLES
                .get_or_init(|| Arc::new(HashMap::new()))
                .clone(),
            command_usage: None,
            handler_index: None,
            denied_action: crate::security::AccessDeniedAction::Notify,
            registry: self.0.registry.clone(),
            access: crate::security::AccessPolicy {
                permission: self.0.permission.clone(),
                level: self.0.level.clone(),
            },
            retry_after: None,
            #[cfg(feature = "fsm")]
            sessions: self.0.sessions.clone(),
        };
        let user = ctx.user_id().ok();
        let chat = ctx.chat_id().ok();
        let key = match self.0.concurrency_scope {
            ConcurrencyScope::User => {
                if user.is_some() {
                    (None, user, None)
                } else {
                    (chat, None, None)
                }
            }
            ConcurrencyScope::Chat => (chat, None, None),
            ConcurrencyScope::UserInChat => (chat, user, None),
            ConcurrencyScope::Concurrent => (None, None, None),
        };
        let concurrent = matches!(self.0.concurrency_scope, ConcurrencyScope::Concurrent)
            || self
                .route_hint(&ctx)
                .is_some_and(|id| self.0.handlers[id].execution == ExecutionMode::Concurrent);
        if concurrent || (chat.is_none() && user.is_none()) {
            return Prepared { ctx, _guard: None };
        }
        let lock = {
            let mut locks = self.0.locks.lock().unwrap_or_else(|e| e.into_inner());
            locks.retain(|_, lock| lock.strong_count() > 0);
            crate::util::compact_map(&mut locks);
            let lock = locks
                .get(&key)
                .and_then(Weak::upgrade)
                .unwrap_or_else(|| Arc::new(AsyncMutex::new(())));
            locks.insert(key, Arc::downgrade(&lock));
            lock
        };
        Prepared {
            ctx,
            _guard: Some(lock.lock_owned().await),
        }
    }
    /// Выполняет цепочку для подготовленного обновления.
    ///
    /// # Параметры
    ///
    /// - `prepared` — контекст и блокировка, полученные от `prepare`.
    ///
    /// # Возвращаемое значение
    ///
    /// Признак обработки обновления или исходная ошибка цепочки.
    pub(crate) async fn dispatch_prepared(&self, prepared: Prepared) -> Result<bool> {
        let Prepared { mut ctx, _guard } = prepared;
        self.intercept(&mut ctx).await
    }
    /// Обрабатывает подготовленное обновление и отправляет обратную связь при ошибке.
    ///
    /// # Параметры
    ///
    /// - `prepared` — контекст и блокировка, полученные от `prepare`.
    ///
    /// # Возвращаемое значение
    ///
    /// Признак обработки обновления или исходная ошибка цепочки.
    pub(crate) async fn dispatch_prepared_with_feedback(&self, prepared: Prepared) -> Result<bool> {
        let Prepared { mut ctx, _guard } = prepared;
        let result = self.intercept(&mut ctx).await;
        if let Err(error) = &result {
            if let Err(feedback_error) = crate::util::catch_user_panic(async {
                self.0.error_handler.handle(ctx, error).await
            })
            .await
            {
                tracing::warn!(%feedback_error, "could not send error feedback");
            }
        }
        result
    }
    /// Перечисляет типы обновлений для регистрации webhook или polling.
    ///
    /// # Возвращаемое значение
    ///
    /// Имена полей JSON Telegram. `message` и `callback_query` идут первыми.
    /// При наличии резервного обработчика добавляются все известные типы.
    pub fn allowed_updates(&self) -> Vec<String> {
        let mut values =
            std::collections::BTreeSet::from(["message".to_owned(), "callback_query".to_owned()]);
        for handler in &self.0.handlers {
            match handler.route {
                Route::Event(kind) => {
                    values.insert(kind.field().into());
                }
                Route::Fallback => {
                    values.extend(
                        crate::event::EventType::all()
                            .iter()
                            .map(|k| k.field().to_owned()),
                    );
                }
                _ => {}
            }
        }
        let mut result = vec!["message".into(), "callback_query".into()];
        values.remove("message");
        values.remove("callback_query");
        result.extend(values);
        result
    }
    /// Ищет самый длинный подходящий путь команды.
    ///
    /// # Параметры
    ///
    /// - `text` — исходный текст сообщения.
    ///
    /// # Возвращаемое значение
    ///
    /// Индекс обработчика и хвост аргументов. Команда для другого бота даёт `Err(())`.
    fn command_route<'a>(
        &self,
        text: &'a str,
    ) -> std::result::Result<Option<(usize, &'a str)>, ()> {
        let text = text.trim_start();
        let Some(first) = text.split_whitespace().next() else {
            return Ok(None);
        };
        let (name, mention) = if first.starts_with('/') {
            first
                .split_once('@')
                .map_or((first, None), |(a, b)| (a, Some(b)))
        } else {
            (first, None)
        };
        if mention.is_some_and(|m| {
            self.0
                .username
                .as_ref()
                .is_none_or(|u| !u.eq_ignore_ascii_case(m))
        }) {
            return Err(());
        }
        for (path, id) in &self.0.commands {
            if !equal_segment(&path[0], name) {
                continue;
            }
            let mut rest = Some(text[first.len()..].trim_start());
            for segment in &path[1..] {
                rest = rest.and_then(|tail| {
                    let token = tail.split_whitespace().next()?;
                    equal_segment(segment, token).then(|| tail[token.len()..].trim_start())
                });
            }
            if let Some(rest) = rest {
                return Ok(Some((*id, rest)));
            }
        }
        Ok(None)
    }
    /// Определяет предварительный маршрут для выбора режима параллелизма.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Индекс подходящей команды или callback, если они найдены.
    fn route_hint(&self, ctx: &Context) -> Option<usize> {
        if let Some(text) = ctx.update.message.as_ref().and_then(|m| m.text.as_deref()) {
            self.command_route(text).ok().flatten().map(|(id, _)| id)
        } else if let Some(data) = ctx
            .update
            .callback_query
            .as_ref()
            .and_then(|q| q.data.as_deref())
        {
            self.0
                .callbacks
                .iter()
                .find(|(pattern, _)| pattern.is_match(data))
                .map(|(_, id)| *id)
        } else {
            None
        }
    }
    /// Выполняет перехватчики вокруг обработки всего обновления.
    ///
    /// # Параметры
    ///
    /// - `ctx` — изменяемый контекст, в котором будет сохранён результат маршрутизации.
    ///
    /// # Возвращаемое значение
    ///
    /// Признак обработки обновления. Послеобработчики выполняются в обратном порядке.
    async fn intercept(&self, ctx: &mut Context) -> Result<bool> {
        use crate::core::spi::UpdateOutcome;
        let mut entered = Vec::new();
        let result = crate::util::catch_user_panic(async {
            for interceptor in &self.0.interceptors {
                entered.push(interceptor);
                if !interceptor.pre_handle(ctx.clone()).await? {
                    return Ok(false);
                }
            }
            self.dispatch_context(ctx).await
        })
        .await;
        let outcome = match &result {
            Ok(true) => UpdateOutcome::Handled,
            Ok(false) => UpdateOutcome::Unmatched,
            Err(error) => UpdateOutcome::Failed(error.to_string()),
        };
        let mut post_error = None;
        for interceptor in entered.into_iter().rev() {
            if let Err(error) = crate::util::catch_user_panic(async {
                interceptor.post_handle(ctx.clone(), outcome.clone()).await;
                Ok(())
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
            Ok(handled) => post_error.map_or(Ok(handled), Err),
        }
    }
    /// Выбирает обработчик команды, callback, FSM-состояния или события.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст, в котором сохраняются извлечённые аргументы и переменные.
    ///
    /// # Возвращаемое значение
    ///
    /// Признак наличия выполненного маршрута или первая ошибка обработчика.
    async fn dispatch_context(&self, ctx: &mut Context) -> Result<bool> {
        let mut matched = None;
        let mut command_arguments = None;
        if let Some(text) = ctx
            .update
            .message
            .as_ref()
            .and_then(|message| message.text.as_deref())
        {
            match self.command_route(text) {
                Err(()) => return Ok(false),
                Ok(Some((id, rest))) => {
                    command_arguments = Some(rest.to_owned());
                    matched = Some(id);
                }
                Ok(None) => {}
            }
        } else if let Some(data) = ctx
            .update
            .callback_query
            .as_ref()
            .and_then(|q| q.data.as_deref())
        {
            for (pattern, id) in &self.0.callbacks {
                if let Some(vars) = match_callback(pattern, data) {
                    ctx.variables = Arc::new(vars);
                    matched = Some(*id);
                    break;
                }
            }
        }
        #[cfg(feature = "fsm")]
        if matched.is_none() && ctx.update.message.is_some() {
            if let (Ok(chat_id), Ok(user_id)) = (ctx.chat_id(), ctx.user_id()) {
                if let Some(value) = self
                    .0
                    .sessions
                    .state(SessionKey { chat_id, user_id })
                    .await?
                {
                    matched = self
                        .0
                        .states
                        .iter()
                        .find(|(state, _)| state == &value)
                        .map(|(_, id)| *id);
                }
            }
        }
        let Some(id) = matched else {
            let kind = ctx.update.event_type();
            let mut handled = false;
            let mut error = None;
            for handler in &self.0.handlers {
                let selected = matches!(&handler.route,Route::Event(event) if Some(*event)==kind);
                if !selected {
                    continue;
                }
                handled = true;
                if let Err(failure) = self.run_handler(ctx, handler, None).await {
                    if error.is_none() {
                        error = Some((failure, ctx.clone()));
                    }
                }
            }
            if !handled {
                if let Some(handler) = self
                    .0
                    .handlers
                    .iter()
                    .find(|h| matches!(h.route, Route::Fallback))
                {
                    return self.run_handler(ctx, handler, None).await.map(|_| true);
                }
            }
            return match error {
                Some((error, failed_context)) => {
                    *ctx = failed_context;
                    Err(error)
                }
                None => Ok(handled),
            };
        };
        let handler = &self.0.handlers[id];
        self.run_handler(ctx, handler, command_arguments).await?;
        Ok(true)
    }
    /// Проверяет доступ и частоту вызовов, разбирает аргументы и запускает обработчик.
    ///
    /// # Параметры
    ///
    /// - `ctx` — изменяемый контекст обновления.
    /// - `handler` — выбранный обработчик.
    /// - `command_arguments` — хвост аргументов команды, если выбран маршрут команды.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку доступа, разбора аргументов или выполнения обработчика.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после успешного завершения обработчика и его цепочки middleware.
    async fn run_handler(
        &self,
        ctx: &mut Context,
        handler: &Handler,
        command_arguments: Option<String>,
    ) -> Result<()> {
        crate::util::catch_user_panic(async {
            ctx.handler_index = self
                .0
                .handlers
                .iter()
                .position(|candidate| std::ptr::eq(candidate, handler));
            ctx.denied_action = handler.denied_action;
            ctx.access
                .check(ctx, &handler.permissions, handler.level)
                .await?;
            if let Some((calls, per)) = handler.rate_limit {
                let id = self
                    .0
                    .handlers
                    .iter()
                    .position(|candidate| std::ptr::eq(candidate, handler))
                    .unwrap_or(usize::MAX);
                use crate::security::RateLimitScope;
                let key = match handler.rate_scope {
                    RateLimitScope::User => (id, Some(ctx.user_id()?), None),
                    RateLimitScope::Chat => (id, None, Some(ctx.chat_id()?)),
                    RateLimitScope::UserInChat => (id, Some(ctx.user_id()?), Some(ctx.chat_id()?)),
                    RateLimitScope::Global => (id, None, None),
                };
                let now = Instant::now();
                let mut buckets = self.0.rates.lock().await;
                buckets.retain(|_, bucket| now.duration_since(bucket.updated) < bucket.period);
                crate::util::compact_map(&mut buckets);
                let bucket = buckets.entry(key).or_insert(RateBucket {
                    period: per,
                    updated: now,
                    tokens: calls as f64,
                });
                let refill = now.duration_since(bucket.updated).as_secs_f64() * calls as f64
                    / per.as_secs_f64();
                bucket.tokens = (bucket.tokens + refill).min(calls as f64);
                bucket.updated = now;
                if bucket.tokens < 1.0 {
                    ctx.retry_after = Some(
                        Duration::try_from_secs_f64(
                            (1.0 - bucket.tokens) * per.as_secs_f64() / calls as f64,
                        )
                        .unwrap_or(per),
                    );
                    return Err(Error::RateLimited);
                }
                bucket.tokens -= 1.0;
            }
            if let Some(arguments) = command_arguments {
                ctx.command_usage = handler.usage.clone();
                if !arguments.is_empty() {
                    ctx.arguments = tokenize(&arguments)?.into();
                }
            }
            Next {
                middleware: self.0.middleware.clone(),
                index: 0,
                handler: handler.call.clone(),
            }
            .run(ctx.clone())
            .await?;
            Ok(())
        })
        .await
    }
}

/// Сравнивает сегменты команды без учёта регистра.
///
/// # Параметры
///
/// - `a` — первый сегмент.
/// - `b` — второй сегмент.
///
/// # Возвращаемое значение
///
/// `true`, если сегменты совпадают после приведения к нижнему регистру.
fn equal_segment(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(b)
    } else {
        a.chars()
            .flat_map(char::to_lowercase)
            .eq(b.chars().flat_map(char::to_lowercase))
    }
}
