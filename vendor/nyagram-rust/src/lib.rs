//! Асинхронный бот-фреймворк Telegram с типизированными запросами Bot API.
//!
//! Зарегистрируйте обработчики в [`Nyagram`], затем создайте [`Dispatcher`]
//! для передачи обновлений из собственного транспорта. Возможности Cargo
//! `polling` и `webhook` включают встроенные транспорты.
//! Прямые запросы к Bot API выполняются через [`Bot`](api::Bot).
//!
//! # Регистрация команды
//!
//! Этот пример работает с отключёнными возможностями Cargo по умолчанию.
//!
//! ```rust
//! use nyagram::prelude::*;
//!
//! let dispatcher = Nyagram::new(Bot::new("123:test")?)
//!     .handler(Handler::command("/hello", |ctx| async move {
//!         ctx.reply("Hello!").await?;
//!         Ok(())
//!     }))
//!     .build()?;
//! # let _ = dispatcher;
//! # Ok::<(), Error>(())
//! ```
//!
//! # Отправка типизированного запроса
//!
//! В [`api::methods`] находятся запросы с типизированными ответами.
//! В [`api::objects`] находятся общие типы клиента и диспетчера.
//!
//! ```rust,no_run
//! use nyagram::api::{methods::SendMessage, Bot};
//!
//! # async fn example(bot: Bot) -> nyagram::api::Result<()> {
//! let message = bot.execute(SendMessage::new("Hello!".into()).chat_id(42)).await?;
//! println!("Sent message {}", message.message_id);
//! # Ok(())
//! # }
//! ```
//!
//! # Возможности Cargo
//!
//! - `macros` по умолчанию включает атрибуты команд, callback, событий и контроллеров.
//! - `polling` по умолчанию включает длительный опрос с поддержкой сохранения позиции.
//! - `full-api` по умолчанию включает дополнительные методы сервисов, контекста и клавиатур.
//!   Типизированные запросы и DTO доступны при любой конфигурации.
//! - `webhook` включает маршрутизатор axum и управление сервером webhook.
//! - `fsm` включает сессии, обработчики состояний и пошаговые сценарии.
//!   `sqlite`, `redis` и `mariadb` добавляют постоянные хранилища и включают `fsm`.
//! - `config` включает настройку через TOML, `i18n` — локализацию ответов.
//! - `multipart` включает отправку файлов, `files` — потоковое скачивание.
//! - `socks` включает прокси SOCKS, `validation` — проверку регулярными выражениями.
//!   `numbers` добавляет целые и десятичные аргументы произвольной точности.
//!
//! # Миграция с Java Nyagram
//!
//! Регистрируйте обработчики напрямую или через процедурные макросы.
//! Зависимости приложения передавайте через [`Nyagram::state`].
//! При включённом `fsm` режим `SessionScope::User` объединяет сессии пользователя
//! в разных чатах, как в Java.
//!
//! Имена методов и типы ответов соответствуют закреплённой схеме Bot API.
//! Аргументы и условия проверки описаны в документации каждого запроса.

// Keep checking the repository guide with its standard features enabled.
#[cfg(all(doctest, feature = "macros", feature = "polling"))]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

pub mod api;
/// Запуск нескольких ботов в одной среде выполнения Tokio.
pub mod bot;
/// HTTP-клиент, настройка транспорта и политика повторов.
pub mod client;
/// Ошибки фреймворка и обратная связь обработчика ошибок.
pub mod exception;
pub use exception::*;
/// Компиляция и сопоставление шаблонов данных обратного вызова.
pub mod callback;
/// Контекст обработчика, извлечение параметров и ответы на команды.
pub mod command;
/// Конструкция приложения Bot и конфигурация времени выполнения.
pub mod core;
/// Маршрут обновления Telegram для зарегистрированных обработчиков.
pub mod dispatcher;
/// Типовые события, полученные из обновлений Telegram.
pub mod event;
/// Сервисы рассылки, действий в чате, платежей и других операций.
pub mod feature;
#[cfg(feature = "fsm")]
/// Постоянные сеансы разговора и многошаговые мастера.
pub mod fsm;
#[cfg(feature = "sqlite")]
pub use fsm::store::SqliteSessionStore;
#[cfg(feature = "config")]
pub mod config;
#[cfg(feature = "i18n")]
/// Выбор языка и поиск перевода.
pub mod i18n;
#[cfg(feature = "mariadb")]
mod mariadb;
/// Командные метаданные и типы расширения приложений.
pub mod meta;
/// Промежуточное программное обеспечение, которое завершает выполнение обработчика.
pub mod middleware;
/// Обновление конвейера исполнения и контроля параллелизма.
pub mod pipeline;
/// Адаптеры хранения для состояния времени выполнения бота.
pub mod repository;
/// Проверки прав, уровни доступа и ограничения частоты.
pub mod security;
pub mod ui;
/// Многоразовая клавиатура, пагинация и помощники по форматированию.
pub mod util;
#[cfg(feature = "validation")]
/// Помощники по проверке аргументов обработчика.
pub mod validation;
#[cfg(feature = "webhook")]
/// Конфигурация Webhook, маршрутизация и жизненный цикл сервера.
pub mod webhook;
pub use callback::validate_pattern;
pub use command::*;
pub use core::Nyagram;
pub use dispatcher::Dispatcher;
#[cfg(feature = "fsm")]
pub use fsm::SessionScope;
#[cfg(feature = "fsm")]
pub use fsm::{
    InMemorySessionStore, MemorySessions, Session, SessionKey, SessionManager, SessionSnapshot,
    SessionStore, StoredSession,
};
pub use meta::*;
pub use middleware::*;
pub use security::{AccessDeniedAction, LevelRequirement, RateLimitScope};
pub use util::*;

/// Тип результата, используемый обработчиками фреймворков и службами приложений.
pub type Result<T = ()> = std::result::Result<T, Error>;
/// Закреплённый в куче `Future` с ограничением `Send` для асинхронных расширений.
pub type BoxFuture<T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send>>;

#[cfg(feature = "macros")]
pub use nyagram_macros::{bot_controller, callback, command, event, menu, FromArgument};
#[cfg(all(feature = "macros", feature = "fsm"))]
pub use nyagram_macros::{scene, state};
/// Общий импорт для создания бота и декларирования обработчиков.
pub mod prelude {
    pub use crate::event::{Event, EventType};
    #[cfg(feature = "redis")]
    pub use crate::fsm::store::RedisSessionStore;
    #[cfg(feature = "i18n")]
    pub use crate::i18n::{LocaleResolver, LocaleService, TranslationResolver};
    #[cfg(feature = "sqlite")]
    pub use crate::SqliteSessionStore;
    pub use crate::{
        api::{methods::SendMessage, Bot, InlineKeyboardButton, InlineKeyboardMarkup, Update},
        AccessDeniedAction, BotController, CommandResult, ConcurrencyScope, Context,
        DefaultErrorHandler, Error, ErrorHandler, ExecutionMode, FromArgument, FromContext,
        GlobalExceptionHandler, Handler, Middleware, Next, Nyagram, RateLimitScope, Reply, Result,
        State,
    };
    #[cfg(feature = "macros")]
    pub use crate::{bot_controller, callback, command, event, menu};
    #[cfg(feature = "mariadb")]
    pub use crate::{fsm::store::MariaDbSessionStore, repository::MariaDbBotStateRepository};
    #[cfg(all(feature = "macros", feature = "fsm"))]
    pub use crate::{scene, state};
    #[cfg(feature = "numbers")]
    pub use crate::{BigDecimal, BigInt};
    #[cfg(feature = "fsm")]
    pub use crate::{
        InMemorySessionStore, MemorySessions, Session, SessionKey, SessionManager, SessionScope,
        SessionSnapshot, SessionStore, StoredSession,
    };
}
