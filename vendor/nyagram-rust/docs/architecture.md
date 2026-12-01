# Соответствие Java Nyagram и Rust

Ориентир — исходный `src/main/java/pro/kaleert/nyagram` из Java Nyagram.
Основная библиотека одна: `nyagram`. Все подсистемы лежат непосредственно
в `src/`; в `macros/` находится только отдельный proc-macro пакет, необходимый
компилятору Rust. Сохраняются имена подсистем и распределение ответственности оригинала. Публичные re-exports и prelude
сохраняют существующий пользовательский API.

| Java | Rust |
| --- | --- |
| `command/CommandContext.java` | `src/command/command_context.rs` |
| `core/ArgumentResolver.java` | `src/command/argument_resolver.rs` |
| `core/registry/CommandRegistry.java` | `src/core/registry/command_registry.rs` |
| `meta/CommandMeta.java` | `src/meta/command_meta.rs` |
| `dispatcher/CommandDispatcherImpl.java` | `src/dispatcher/command_dispatcher.rs` |
| `core/UpdateProcessor.java` | `src/core/update_processor.rs` |
| `callback/CallbackPatternParser.java` | `src/callback/callback_pattern_parser.rs` |
| `middleware/*` | `src/middleware/` |
| `security/LevelRequired.java`, `security/spi/*` | `src/security/`, `security/spi/` |
| `exception/GlobalExceptionHandler.java` | `src/exception/` |
| `fsm/SessionManager.java` | `src/fsm/session_manager.rs` |
| `fsm/store/InMemorySessionStore.java` | `src/fsm/store/in_memory_session_store.rs` |
| `util/CommandTokenizer.java`, `util/HelpGenerator.java` | `src/util/command_tokenizer.rs`, `util/help_generator.rs` |
| `util/keyboard/InlineKeyboardBuilder.java` | `src/util/keyboard/inline_keyboard_builder.rs` |
| `client/NyagramClient.java` | `src/client/nyagram_client.rs` |
| `api/objects/*` | `src/api/objects/` |
| `api/methods/send/SendMessage.java` | `src/api/methods/send/send_message.rs` |
| `api/meta/TelegramMethod.java` | `src/api/meta/telegram_method.rs` |
| Аннотации команд/callback/контроллеров | `macros/src/annotation/` |

В Java регистрация опирается на Spring и рефлексию. В Rust макрос генерирует
адаптеры, контроллер передаётся явно, а поля и `State<T>` предоставляют сервисы.
`FromContext` даёт расширяемые async-extractors для приложения. `Context`,
`State<T>` и `Session<T>` реализуют тот же trait.

При обработке dispatcher выбирает маршрут, проверяет права и уровень,
проверяет rate limit, разбирает аргументы и запускает middleware/handler.
Разбор маршрутов и реестр общие для отдельных функций и контроллеров.
Справка использует тот же `AccessPolicy`, но не расходует rate limit.
Метаданные справки не содержат замыканий обработчиков, поэтому контексты
не образуют цикл владения с контроллерами.

По умолчанию обновления одного пользователя сериализуются. Область можно выбрать
через ConcurrencyScope; отдельным командам/callback доступен Concurrent.
FSM использует memory, SQLite либо Redis с TTL и атомарным compare-exchange.
SessionScope выбирает user либо пару chat/user. Token bucket хранит только
счётчик и время; области лимита также настраиваются.
ErrorHandler и typed GlobalExceptionHandler заменяют Spring advice.

Webhook на axum использует тот же dispatcher, проверяет secret header,
ограничивает параллелизм и ведёт ограниченный кеш доставленных ID. Регистрация
и удаление webhook через Telegram API выполняются явно.

Полная API-модель генерируется из закреплённой схемы в `src/api/objects` и
`src/api/methods`.
Multipart читает файлы потоком, InputFile разделяет buffers через Bytes/Arc.
AppState, реестры и типизированный Update разделяются между клонами Context.
EventRegistry, Wizard, UIRegistry,
BroadcastManager и сервисы находятся в одноимённых исходнику подсистемах.

Подробная [карта паритета](parity.md), [генерация API](api-generation.md),
[хранилища](storage.md), [runtime](runtime.md), [измерения RAM](memory.md).
