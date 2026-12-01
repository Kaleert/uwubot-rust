use crate::*;

/// Публичные ответы намеренно отделены от внутренних диагностических данных.
pub trait ErrorHandler: Send + Sync + 'static {
    /// Обрабатывает ошибку диспетчера для текущего обновления и сообщает о сбоях доставки обратной связи.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    /// - `error` — ошибка, которую обрабатывает или преобразует метод.
    ///
    /// # Возвращаемое значение
    ///
    /// Задача обработки ошибки. Результат отражает, удалось ли доставить обратную связь.
    fn handle(&self, ctx: Context, error: &Error) -> BoxFuture<Result<()>>;
}
/// Обеспечивает обратную связь с пользователем для известных восстанавливаемых ошибок диспетчера.
#[derive(Default)]
pub struct DefaultErrorHandler;
/// Причина, по которой фреймворк показывает пользователю сообщение об ошибке.
enum Feedback {
    /// Аргументы команды не прошли разбор или проверку.
    Arguments(String),
    /// Данные нажатой кнопки не соответствуют ожидаемому формату.
    Callback,
    /// У пользователя отсутствуют права доступа к обработчику.
    Denied,
    /// Превышена допустимая частота вызовов обработчика.
    RateLimit(u64),
}
impl Feedback {
    /// Формирует локализованный текст ошибки на основе текущего контекста.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Локализованный текст сообщения об ошибке.
    #[cfg(feature = "i18n")]
    fn render(self, ctx: &Context) -> Result<String> {
        match self {
            Self::Arguments(usage) => ctx
                .translate("error.arguments")?
                .param("usage", usage)
                .render(),
            Self::Callback => ctx.translate("error.callback")?.render(),
            Self::Denied => ctx.translate("error.denied")?.render(),
            Self::RateLimit(seconds) => ctx
                .translate("error.rate_limit")?
                .param("seconds", seconds)
                .render(),
        }
    }
    #[cfg(not(feature = "i18n"))]
    fn render(self, _ctx: &Context) -> Result<String> {
        Ok(match self {
            Self::Arguments(usage) => format!("Неверные аргументы.\nИспользование: {usage}"),
            Self::Callback => "Некорректные данные кнопки. Откройте меню заново.".into(),
            Self::Denied => "Недостаточно прав для этого действия.".into(),
            Self::RateLimit(seconds) => format!("Слишком часто. Повторите через {seconds} сек."),
        })
    }
}
impl ErrorHandler for DefaultErrorHandler {
    fn handle(&self, ctx: Context, error: &Error) -> BoxFuture<Result<()>> {
        let feedback = match error {
            Error::Argument(_) if ctx.update.callback_query.is_some() => Some(Feedback::Callback),
            Error::Argument(_) => ctx.command_usage.clone().map(Feedback::Arguments),
            Error::PermissionDenied(_) | Error::LevelDenied => {
                use crate::security::AccessDeniedAction::*;
                if matches!(ctx.denied_action, LogWarning | Ban) {
                    tracing::warn!(user_id = ctx.user_id().ok(), "access denied");
                }
                match ctx.denied_action {
                    Silent | LogWarning => None,
                    Notify | Ban => Some(Feedback::Denied),
                }
            }
            Error::RateLimited => Some(Feedback::RateLimit(
                ctx.retry_after
                    .map(|d| d.as_secs() + u64::from(d.subsec_nanos() > 0))
                    .unwrap_or(1)
                    .max(1),
            )),
            _ => None,
        };
        Box::pin(async move {
            if let Some(feedback) = feedback {
                let text = feedback.render(&ctx)?;
                if ctx.update.callback_query.is_some() {
                    ctx.answer_callback(Some(&text)).await?;
                } else {
                    ctx.reply(text).await?;
                }
            }
            Ok(())
        })
    }
}

/// Ошибки, возвращаемые фреймворком, обработчиками и клиентом Bot API.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Ошибка приложения, которая может быть сопоставлена конкретным типом в рекомендациях по глобальным
    /// исключениям.
    #[error("{0}")]
    Custom(std::sync::Arc<dyn std::error::Error + Send + Sync>),
    /// Ошибка локализации.
    #[error("translation: {0}")]
    Translation(String),
    /// Основной провал I/O.
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    /// Ошибка, вернувшаяся клиентом Bot API.
    #[error(transparent)]
    Api(#[from] crate::api::Error),
    /// Недействительная конфигурация или вход строителя.
    #[error("configuration: {0}")]
    Configuration(String),
    /// Неспособность зарегистрировать компонент приложения, такой как обработчик.
    #[error("registration: {0}")]
    Registration(String),
    /// Некорректный аргумент команды или данные callback.
    #[error("argument: {0}")]
    Argument(String),
    /// В текущем обновлении отсутствует поле, требуемое операцией.
    #[error("missing context: {0}")]
    MissingContext(&'static str),
    /// Запрошенная зависимость от заявки не была зарегистрирована.
    #[error("missing application state: {0}")]
    MissingState(&'static str),
    /// Абоненту не хватает необходимого разрешения.
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    /// У пользователя недостаточный уровень доступа.
    #[error("access level denied")]
    LevelDenied,
    /// Запрос превысил сконфигурированный лимит тарифа.
    #[error("rate limit exceeded")]
    RateLimited,
    /// Хранение сеанса, параллелизм или ошибка сериализации.
    #[error("session: {0}")]
    Session(String),
    /// Асинхронное задание не удалось успешно выполнить.
    #[error("handler task: {0}")]
    Task(String),
}

impl Error {
    /// Обертывает ошибку приложения, сохраняя его тип для совета по исключению.
    ///
    /// # Параметры
    ///
    /// - `error` — ошибка, которую обрабатывает или преобразует метод.
    ///
    /// # Возвращаемое значение
    ///
    /// Ошибка Nyagram, оборачивающая переданную пользовательскую ошибку.
    pub fn custom(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Custom(std::sync::Arc::new(error))
    }
}
mod global_exception_handler;
pub use global_exception_handler::GlobalExceptionHandler;
