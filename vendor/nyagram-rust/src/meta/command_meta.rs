use crate::*;
use std::{future::Future, sync::Arc, time::Duration};
/// Тип адаптера для асинхронного вызова обработчика.
pub(crate) type HandlerFn = Arc<dyn Fn(Context) -> BoxFuture<Result<()>> + Send + Sync>;
/// Тип функции, проверяющей доступ пользователя к обработчику.
pub(crate) type PermissionFn =
    Arc<dyn Fn(Context, String) -> BoxFuture<Result<bool>> + Send + Sync>;
#[derive(Clone)]
/// Описывает, какие обновления вызывают обработчика.
pub enum Route {
    /// Ошибка регистрации при преобразовании аргумента маршрута.
    Invalid(String),
    /// Соревнуется с признанным событием Telegram.
    Event(crate::event::EventType),
    /// Запускается, когда никакой другой маршрут не обрабатывает обновление.
    Fallback,
    /// Соответствует командному пути или текстовому триггеру.
    Command {
        /// Канонический путь, выбранный при регистрации.
        path: String,
        /// Дополнительные пути, которые выбирают тот же обработчик.
        aliases: Vec<String>,
    },
    /// Соответствует шаблону данных обратного вызова.
    Callback(String),
    /// Соответствует серийному состоянию сессии FSM.
    #[cfg(feature = "fsm")]
    State(serde_json::Value),
}
#[derive(Clone)]
/// Асинхронный обработчик с политикой маршрута и отправки.
///
/// Постройте его напрямую или используйте макро атрибут, а затем зарегистрируйте его на [`Nyagram`]. Методы
/// конструктора настраивают помощь, доступ и выполнение.
pub struct Handler {
    /// Маршрут используется для выбора этого обработчика.
    pub route: Route,
    /// Человеческий текст, отображаемый в командной помощи.
    pub description: String,
    /// Группа командной помощи.
    pub category: String,
    /// Синтаксис, показанный после ошибки парсинга аргумента, если он настроен.
    pub usage: Option<String>,
    /// Скрывает ли помощь этот маршрут. Скрытые обработчики все еще отправляются.
    pub hidden: bool,
    /// Требуемый диапазон уровней доступа при настройке.
    pub level: Option<LevelRequirement>,
    /// Требуются именованные разрешения.
    pub permissions: Vec<String>,
    /// Разрешены вызовы и интервал пополнения, при настройке.
    pub rate_limit: Option<(usize, Duration)>,
    /// Идентификатор, используемый для ключа ведра с ограничением скорости.
    pub rate_scope: crate::security::RateLimitScope,
    /// Дождется ли диспетчер последовательного выполнения слота.
    pub execution: ExecutionMode,
    /// Политика обратной связи, когда доступ запрещен.
    pub denied_action: crate::security::AccessDeniedAction,
    /// Вызывает адаптер обработчика с текущим контекстом.
    pub(crate) call: HandlerFn,
}

/// Группа обработчиков, совместно использующих один собственный, безопасный для потока экземпляр
/// контроллера. Обычно реализуется `#[bot_controller]`.
pub trait BotController: Send + Sync + 'static {
    /// Возвращает маршрутизаторы, принадлежащие этому экземпляру контроллера.
    ///
    /// # Возвращаемое значение
    ///
    /// Список маршрутов, которые контроллер регистрирует в приложении.
    fn handlers(self: Arc<Self>) -> Vec<Handler>;
}
impl Handler {
    /// Запускается для обновлений выбранного вида событий.
    ///
    /// # Параметры
    ///
    /// - `event` — тип события Telegram, на которое реагирует обработчик.
    /// - `f` — асинхронная функция маршрута, принимающая контекст обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовый обработчик с указанным маршрутом и функцией.
    pub fn event<F, Fut>(event: crate::event::EventType, f: F) -> Self
    where
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Self::new(Route::Event(event), f)
    }
    /// Запускается, когда никакой другой маршрут не обрабатывает обновление.
    ///
    /// # Параметры
    ///
    /// - `f` — асинхронная функция маршрута, принимающая контекст обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовый обработчик с указанным маршрутом и функцией.
    pub fn fallback<F, Fut>(f: F) -> Self
    where
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Self::new(Route::Fallback, f)
    }
    /// Запускается для данной команды или триггера текста.
    ///
    /// # Параметры
    ///
    /// - `path` — имя команды без начального слеша.
    /// - `f` — асинхронная функция маршрута, принимающая контекст обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовый обработчик с указанным маршрутом и функцией.
    pub fn command<F, Fut>(path: &str, f: F) -> Self
    where
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Self::new(
            Route::Command {
                path: path.into(),
                aliases: Vec::new(),
            },
            f,
        )
        .usage(path)
    }
    /// Запускается для шаблона обратной связи, такого как `profile:{id}`.
    ///
    /// # Параметры
    ///
    /// - `pattern` — шаблон данных callback с именованными захватами.
    /// - `f` — асинхронная функция маршрута, принимающая контекст обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовый обработчик с указанным маршрутом и функцией.
    pub fn callback<F, Fut>(pattern: &str, f: F) -> Self
    where
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Self::new(Route::Callback(pattern.into()), f)
    }
    /// Бегает за совпадающим серийным состоянием сессии. Требуется `fsm`.
    ///
    /// # Параметры
    ///
    /// - `state` — значение состояния диалога.
    /// - `f` — асинхронная функция маршрута, принимающая контекст обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовый обработчик с указанным маршрутом и функцией.
    #[cfg(feature = "fsm")]
    pub fn state<S, F, Fut>(state: S, f: F) -> Self
    where
        S: serde::Serialize,
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        // Serialization errors become registration errors rather than a panic.
        match serde_json::to_value(state) {
            Ok(value) => Self::new(Route::State(value), f),
            Err(e) => Self::new(Route::Invalid(format!("invalid state: {e}")), f),
        }
    }
    /// Создаёт обработчик из метаданных и адаптера вызова.
    ///
    /// # Параметры
    ///
    /// - `route` — готовое описание маршрута.
    /// - `f` — асинхронная функция маршрута, принимающая контекст обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовый обработчик с указанным маршрутом и функцией.
    fn new<F, Fut>(route: Route, f: F) -> Self
    where
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Self {
            route,
            description: String::new(),
            category: "General".into(),
            usage: None,
            hidden: false,
            level: None,
            permissions: Vec::new(),
            rate_limit: None,
            rate_scope: crate::security::RateLimitScope::User,
            execution: ExecutionMode::Sequential,
            denied_action: crate::security::AccessDeniedAction::Notify,
            call: Arc::new(move |ctx| Box::pin(f(ctx))),
        }
    }
    /// Добавляет псевдонимы в командный маршрут.
    ///
    /// # Параметры
    ///
    /// - `aliases` — дополнительные имена или пути команды.
    ///
    /// # Возвращаемое значение
    ///
    /// Обработчик с обновлёнными метаданными маршрута.
    pub fn aliases(mut self, aliases: &[&str]) -> Self {
        if let Route::Command {
            aliases: existing, ..
        } = &mut self.route
        {
            existing.extend(aliases.iter().map(|s| (*s).into()));
        }
        self
    }
    /// Устанавливает группу помощи.
    ///
    /// # Параметры
    ///
    /// - `value` — название категории команды в справке.
    ///
    /// # Возвращаемое значение
    ///
    /// Обработчик с обновлёнными метаданными маршрута.
    pub fn category(mut self, value: &str) -> Self {
        self.category = value.into();
        self
    }
    /// Устанавливает текст, показанный в командной помощи.
    ///
    /// # Параметры
    ///
    /// - `value` — описание команды для справки.
    ///
    /// # Возвращаемое значение
    ///
    /// Обработчик с обновлёнными метаданными маршрута.
    pub fn description(mut self, value: &str) -> Self {
        self.description = value.into();
        self
    }
    /// Установите синтаксис, показанный, когда анализ аргументов команды не удается.
    ///
    /// # Параметры
    ///
    /// - `value` — образец синтаксиса вызова команды.
    ///
    /// # Возвращаемое значение
    ///
    /// Обработчик с обновлёнными метаданными маршрута.
    pub fn usage(mut self, value: &str) -> Self {
        self.usage = Some(value.into());
        self
    }
    /// Переключает видимость в командной помощи.
    ///
    /// # Параметры
    ///
    /// - `hidden` — скрыть команду из автоматически формируемой справки.
    ///
    /// # Возвращаемое значение
    ///
    /// Обработчик с обновлёнными метаданными маршрута.
    pub fn hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }
    /// Требуется уровень в инклюзивном диапазоне.
    ///
    /// # Параметры
    ///
    /// - `min` — необязательный минимальный уровень.
    /// - `max` — необязательный максимальный уровень.
    ///
    /// # Возвращаемое значение
    ///
    /// Обработчик с обновлёнными метаданными маршрута.
    pub fn level(mut self, min: i32, max: i32) -> Self {
        self.level = Some(LevelRequirement { min, max });
        self
    }
    /// Добавлено именованное требование разрешения.
    ///
    /// # Параметры
    ///
    /// - `value` — имя обязательного разрешения.
    ///
    /// # Возвращаемое значение
    ///
    /// Обработчик с обновлёнными метаданными маршрута.
    pub fn permission(mut self, value: &str) -> Self {
        self.permissions.push(value.into());
        self
    }
    /// Устанавливает обратную связь для сбоев доступа.
    ///
    /// # Параметры
    ///
    /// - `action` — правило ответа на отказ в доступе.
    ///
    /// # Возвращаемое значение
    ///
    /// Обработчик с обновлёнными метаданными маршрута.
    pub fn denied_action(mut self, action: crate::security::AccessDeniedAction) -> Self {
        self.denied_action = action;
        self
    }
    /// Устанавливает режим выполнения маршрута.
    ///
    /// # Параметры
    ///
    /// - `mode` — режим выполнения выбранного обработчика.
    ///
    /// # Возвращаемое значение
    ///
    /// Обработчик с обновлёнными метаданными маршрута.
    pub fn execution(mut self, mode: ExecutionMode) -> Self {
        self.execution = mode;
        self
    }
    /// Устанавливает идентификатор, используемый для ограничения ставки.
    ///
    /// # Параметры
    ///
    /// - `scope` — область действия лимита, например пользователь или чат.
    ///
    /// # Возвращаемое значение
    ///
    /// Обработчик с обновлёнными метаданными маршрута.
    pub fn rate_scope(mut self, scope: crate::security::RateLimitScope) -> Self {
        self.rate_scope = scope;
        self
    }
    /// Позволяет вспышку `calls` пополнить за интервал `per`.
    ///
    /// # Параметры
    ///
    /// - `calls` — число вызовов, разрешённых за период.
    /// - `per` — продолжительность периода ограничения вызовов.
    ///
    /// # Возвращаемое значение
    ///
    /// Обработчик с обновлёнными метаданными маршрута.
    pub fn rate_limit(mut self, calls: usize, per: Duration) -> Self {
        self.rate_limit = Some((calls, per));
        self
    }
}

/// Зарегистрированные метаданные команд, используемые для отправки и генерации помощи.
#[derive(Debug, Clone)]
pub struct CommandMeta {
    /// Канонический командный путь.
    pub path: String,
    /// Альтернативные пути, которые разрешают эту команду.
    pub aliases: Vec<String>,
    /// Описание, представленное в помощь.
    pub description: String,
    /// Группа, в которой помощь перечисляет команду.
    pub category: String,
    /// Синтаксис отображается в ошибках помощи и аргументации.
    pub usage: String,
    /// Означает ли это, что команда опущена с помощью.
    pub hidden: bool,
    /// Названы разрешения, необходимые для вызова команды.
    pub permissions: Vec<String>,
    /// Факультативный диапазон разрешенных уровней доступа.
    pub level: Option<LevelRequirement>,
}

/// Использует ли маршрут сконфигурированную область секвенирования.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ExecutionMode {
    /// Ожидает каких-либо более ранних обновлений в том же объеме.
    #[default]
    Sequential,
    /// Пропускает блокировку секвенирования по каждой области.
    Concurrent,
}
/// Обновления групп, которые должны работать последовательно.
#[derive(Debug, Clone, Copy, Default)]
pub enum ConcurrencyScope {
    /// Группируется пользователем и возвращается в чат, когда пользователь недоступен.
    #[default]
    User,
    /// Группы по чату.
    Chat,
    /// Группы по сочетанию пользователя и чата.
    UserInChat,
    /// Позволяет независимое выполнение всех обновлений.
    Concurrent,
}
