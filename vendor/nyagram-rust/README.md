# Nyagram RS

Декларативный Telegram-фреймворк на Rust: команды и callback через атрибуты,
асинхронный HTTP-клиент, middleware и типизированные диалоги.

**Версия 0.1.0, публичный Rust API ещё может меняться.** Реализованы подсистемы
Java Nyagram 1.2.4 и типизированная поверхность Bot API 10.4: 425 типов схемы
и 193 метода. Одна библиотека, явная регистрация, общий асинхронный HTTP-клиент,
без JVM и обязательной базы. [Карта паритета и отложенные спорные контракты](docs/parity.md).
[Измерения памяти](docs/memory.md).

## Быстрый запуск

Требуется Rust 1.95+. Из корня workspace:

```sh
export TELEGRAM_BOT_TOKEN='токен_от_BotFather'
cargo run -p nyagram --example hello
# Диалог регистрации с FSM:
cargo run -p nyagram --features fsm --example registration
# Команды и callback в одном контроллере:
cargo run -p nyagram --example controller
```

Переменная читается из окружения; `.env` автоматически не загружается.
Сетевые тесты используют локальный сервер и не требуют настоящего токена.
Для реального запуска polling у бота не должно быть активного webhook.

Для подключения из другого проекта до публикации на crates.io:

```toml
[dependencies]
nyagram = { path = "../nyagram-rust", features = ["fsm"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

Имя зависимости должно оставаться `nyagram`: сгенерированные адаптеры используют
этот путь. `macros` и `polling` включены по умолчанию; `fsm` включается отдельно.
Можно использовать `default-features = false` и вручную создавать `Handler`.

```rust,no_run
use nyagram::prelude::*;

#[command("/start", aliases = ["/hello"], description = "Приветствие")]
async fn start(ctx: Context) -> Result<()> {
    ctx.reply("Привет из Nyagram RS! 🦀").await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    Nyagram::from_env()?.command(start).run().await
}
```

`from_env()` возвращает `Result`: отсутствие токена — обычная ошибка конфигурации.
Макрос превращает функцию в фабрику `fn() -> Handler`. Передавай её в `.command`
или `.callback`; для ручного адаптера есть `.handler(Handler::command(...))`.

## Команды и аргументы

```rust
use nyagram::prelude::*;
use std::time::Duration;

#[command("/ban")]
#[permission("admin.ban")]
#[rate_limit(calls = 5, per = "1m")]
async fn ban(
    ctx: Context,
    #[arg] username: String,
    #[arg] duration: Duration,
    #[flag(short = 'f')] force: bool,
    #[arg] reason: Option<String>,
) -> Result<()> {
    ctx.reply(format!("{username}: {duration:?}, force={force}, {reason:?}")).await?;
    Ok(())
}
```

Вызов: `/ban @spammer 24h -f "повторный спам"`.

- `Context`, `State<T>` и `Session<T>` не расходуют аргументы пользователя.
- `#[arg]` поддерживает строки, числовые типы, `bool`, `Duration` и собственные
  типы с `FromArgument`. Для длительности доступны `y`, `M`, `w`, `d`, `h`, `m`, `s`
  и составные значения `1d2h30m`; число без суффикса означает секунды.
  В `Option<Duration>` значения `inf` и `навсегда` означают бессрочность.
  Bool принимает также `да/нет`, `yes/no`, `on/off`, `1/0`, `+/-`.
  Feature `numbers` включает `BigInt` и `BigDecimal`; дробные аргументы
  принимают и точку, и запятую. [Подробности парсеров и сценариев](docs/runtime-followup.md).
- `Option<T>` — необязательный позиционный аргумент. Обязательные идут перед ним.
- `#[flag] silent_mode: bool` даёт `--silent-mode`; `short = 's'` добавляет `-s`.
  Флаги извлекаются до позиционных аргументов, до разделителя `--`.
  Слитные короткие флаги (`-fs`) не поддерживаются.
- Поддерживаются одинарные/двойные кавычки, пустые строки и экранирование.
  Незакрытые кавычки, лишние аргументы и повторные флаги возвращают ошибку.
- Вложенные команды (`/admin ban`) выбираются по самому длинному пути.
  Дубликаты путей и алиасов запрещены при `.build()` / `.run()`.
- `/start@MyBot` проверяется по имени бота. Polling получает его через `getMe`;
  при ручном `Dispatcher::dispatch` задай `.bot_username("MyBot")`.

При запуске через polling ошибки аргументов автоматически получают ответ в том
же чате и теме, например:

```text
Неверные аргументы.
Использование: /greet <name> [-l]
```

Синтаксис генерируется макросом: `<name>` — обязательный аргумент, `[name]` —
необязательный, `[-l]` или `[--loud]` — флаг. Внедряемые зависимости в подсказку
не входят. Для алиаса показывается основной путь команды. Ручному обработчику
можно задать синтаксис через `Handler::command(...).usage("/command <value>")`.
Проверки доступа и лимитов выполняются до разбора аргументов. В ответ не
включаются входной текст и внутренние ошибки приложения. Ошибка аргументов
callback подтверждается уведомлением, а не командной подсказкой.

Атрибут `#[command]` должен стоять **выше** `#[permission]`, `#[level]` и `#[rate_limit]`:
он считывает их как метаданные. Обработчики — безопасные `async fn` без generics
и `self`. Для методов с `&self` используй `#[bot_controller]`.

## Контроллеры

`#[bot_controller]` собирает методы одного `impl` в группу обработчиков.
Сервисы передаются через поля структуры; `.controller(instance)` передаёт её
приложению. Все методы используют один экземпляр через `Arc`, без требования
`Clone` к контроллеру или его сервисам.

```rust,no_run
use nyagram::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};

struct UserController { visits: AtomicU64 }

#[bot_controller]
impl UserController {
    #[command("/start", aliases = ["/hello"])]
    async fn start(&self, ctx: Context) -> Result<()> {
        let visits = self.visits.fetch_add(1, Ordering::Relaxed) + 1;
        ctx.reply(format!("Визит №{visits}")).await?;
        Ok(())
    }

    #[callback("profile:open:{id}")]
    async fn profile(&self, ctx: Context, #[var] id: i64) -> Result<()> {
        ctx.answer_callback(None).await?;
        ctx.edit(format!("Профиль №{id}")).await
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    Nyagram::from_env()?
        .controller(UserController { visits: AtomicU64::new(0) })
        .run().await
}
```

Внутри контроллера работают `#[command]`, `#[callback]`, `#[state]` (с feature
`fsm`), аргументы, флаги, `Context`, `State<T>`, `Session<T>`, permissions и
rate limits. Дубликаты с отдельными функциями и другими контроллерами проверяются
при регистрации. Методы без маршрута остаются обычными вспомогательными методами;
обработчики тоже можно вызывать напрямую с исходной сигнатурой.

Один тип контроллера должен иметь один `#[bot_controller]` impl. Generic impl
поддерживаются с подходящими bounds. Сам контроллер должен быть
`Send + Sync + 'static`; обработчики принимают `&self`, без `&mut self`,
потребления `self` и generics на методе. Для изменяемого общего состояния
используй атомики или подходящий mutex. `#[cfg]` и `#[cfg_attr]` на методах
применяются также к их регистрации.

Неподдерживаемые сигнатуры выявляются при компиляции:

```compile_fail
use nyagram::prelude::*;
struct Invalid;
#[bot_controller]
impl Invalid {
    #[command("/start")]
    async fn start(&mut self) -> Result<()> { Ok(()) }
}
```

Пример с сервисом в поле, клавиатурой и проверкой владельца профиля:
[controller.rs](examples/controller.rs).

Короткая проверка после запуска `cargo run -p nyagram --example controller`:

- `/greet` — подсказка `/greet <name> [-l]`.
- `/greet Вася Пупкин` — подсказка о синтаксисе; имя из нескольких слов нужно заключать в кавычки.
- `/greet "Вася` — подсказка из-за незакрытой кавычки.
- `/greet "Вася Пупкин" -l` — приветствие заглавными буквами.
- `/start` и кнопка профиля продолжают работать после ошибочных команд.

## Callback и клавиатуры

```rust
use nyagram::prelude::*;

#[callback("profile:open:{id}")]
async fn profile(ctx: Context, #[var] id: i64) -> Result<()> {
    ctx.answer_callback(None).await?;
    ctx.edit(format!("Профиль №{id}")).await
}
```

Переменные могут находиться внутри строки, например `open_{id}/name={name}`.
Значения непустые и могут содержать разделители. Имена должны быть уникальными; `#[var]` проверяется макросом. Пересекающиеся шаблоны запрещены при
регистрации, включая пересечение литерала с переменной. Неверный тип значения
возвращает `Error::Argument`. Inline callback без сообщения также поддерживается
в `Context::edit`. Недоступные сообщения (`date = 0`) редактировать нельзя.

Для кнопок используй `InlineKeyboardMarkup` и `InlineKeyboardButton::callback`:
полный пример есть в [hello.rs](examples/hello.rs).
Callback нужно явно подтверждать через `answer_callback`, чтобы клиент Telegram
убрал индикатор ожидания.

## Зависимости, middleware и доступ

`.state(service)` сохраняет сервис по его конкретному типу, `State<Service>`
выдаёт общий `Arc<Service>` через `Deref`. `Service` должен быть `Send + Sync`.
Повторный `.state` одного типа заменяет значение; отсутствие зависимости
возвращает `Error::MissingState`.

```rust
use nyagram::prelude::*;

struct Logging;
impl Middleware for Logging {
    fn handle(&self, ctx: Context, next: Next) -> nyagram::BoxFuture<Result<()>> {
        Box::pin(async move {
            eprintln!("update {}", ctx.update.update_id);
            next.run(ctx).await
        })
    }
}
```

Middleware оборачивают совпавший обработчик в порядке регистрации. Можно
выполнить код до/после `next.run(ctx).await` или остановить цепочку. Проверки
permissions, level и rate limit выполняются **до** middleware и extractors.

Защищённые обработчики требуют явно заданного `.permission_checker(...)`;
без него регистрация завершается ошибкой. Проверяющий callback получает
`Context` и строку permission и асинхронно возвращает `Result<bool>`.
Сопоставление ролей и прав задаёт приложение — фреймворк не доверяет входящим
callback data. Например, для фиксированного администратора:

```rust
# use nyagram::prelude::*;
# fn example(bot: Bot, admin_id: i64) -> Nyagram {
Nyagram::new(bot).permission_checker(move |ctx, permission| async move {
    Ok(ctx.user_id()? == admin_id && permission == "admin.ban")
})
# }
```

Rate limit использует token bucket: по умолчанию отдельно для маршрута и пользователя
во всех чатах. `.rate_scope(RateLimitScope::Chat)` выбирает лимит чата; также есть
UserInChat и Global.
Просроченные корзины очищаются при следующем лимитируемом вызове. Permissions
проверяются раньше лимитов. Лимиты общие для клонированного диспетчера, но
не распределены между процессами. Ошибки обработчика также расходуют лимит.

## Справка, уровни и extractors

`#[command("/help", description = "Справка")]` с вызовом
`ctx.reply_help().await` отправляет справку, разбитую на безопасные по длине
страницы. `ctx.help_text()` возвращает текст, `ctx.available_commands()` —
метаданные. Показываются описанные команды с разрешённым доступом; `hidden = true`
скрывает команду из справки, сохраняя возможность вызова. Алиасы отображаются
рядом с основным синтаксисом, дубликаты не создаются.

`#[level(min = 10, max = 20)]` задаёт включительный диапазон уровней.
Приложение предоставляет `.level_provider(|ctx| async move { ... })`,
возвращающий `Result<i32>`. По умолчанию диапазон аннотации — 0..=i32::MAX.
Без provider защищённый маршрут не регистрируется. Справка и dispatcher
используют одну проверку permissions/level; генерация справки не расходует лимиты.

Все параметры без `#[arg]`, `#[var]`, `#[flag]` извлекаются через `FromContext`.
Этот trait уже реализован для `Context`, `State<T>`, `Session<T>`; приложение
может реализовать его для своего типа без изменения макросов:

```rust
use nyagram::prelude::*;
struct UserId(i64);
impl FromContext for UserId {
    fn from_context(ctx: Context) -> nyagram::BoxFuture<Result<Self>> {
        Box::pin(async move { Ok(Self(ctx.user_id()?)) })
    }
}
#[command("/me")]
async fn me(ctx: Context, user: UserId) -> Result<()> {
    ctx.reply(format!("Твой ID: {}", user.0)).await?;
    Ok(())
}
```

`InlineKeyboardBuilder` доступен из `nyagram::util::keyboard` и корневого
`nyagram`; он собирает строки кнопок и проверяет длину callback data в байтах.
Полный тестовый бот с этими подсистемами запускается так:

```sh
TELEGRAM_BOT_TOKEN='твой_токен' cargo run -p nyagram --features fsm --example controller
```

Проверь `/help`, `/whoami`, `/greet`, `/denied`, `/limited`, `/badbutton`,
`/register`, `/status`, `/cancel`. Полный чеклист и настройка администратора:
[docs/testing.md](docs/testing.md).

## FSM в памяти

Включи `fsm`. Определяй состояния как enum с `Serialize + Deserialize`,
используй `#[state(MyState::Waiting)]` и `Session<MyState>`.
[registration.rs](examples/registration.rs) показывает полный диалог.

- Ключ сессии — `(chat_id, user_id)`; inline callback без чата сессию не получает.
- `set_state`, `state`, `set_data`, `data`, `clear` работают через общий store.
- TTL по умолчанию — 30 минут. Запись продлевает TTL, чтение — нет.
  Настройка: `.sessions(MemorySessions::new(duration))`.
- Истёкшие записи удаляются при обращениях к store; `prune()` позволяет очищать
  их отдельной периодической задачей.
- Обработчики одной сессии сериализуются диспетчером. `Session::update` даёт
  атомарное изменение типизированного состояния даже при самостоятельном
  создании конкурентных задач или использовании одного store разными менеджерами. Отдельные вызовы `set_data` и `set_state`
  не являются одной транзакцией.
- Сначала проверяются команды, затем обработчик состояния для сообщений.
  Несовпавшая команда тоже может попасть в активный диалог.
- `SessionStore` в `fsm/spi` определяет `load`, атомарный `compare_exchange` и
  `prune`. Поставляются memory-адаптер, опциональные SQLite и Redis.
- `SessionManager` повторяет конфликтующие операции с актуальной версией, до 128
  попыток. Closure в `Session::update` должна быть чистой: при конфликте она может
  вызываться повторно. Внешние побочные действия выполняй после успешного update.
- `Session::clear().await?` теперь возвращает `Result`, чтобы не терять ошибки
  стороннего хранилища. Это изменение API относительно первоначального MVP.
- Memory-сессии теряются при перезапуске. Для своего адаптера используй
  `.session_store(store, ttl)`; `.sessions(MemorySessions::new(ttl))` сохранён.

## SQLite и i18n

Feature `sqlite` включает устойчивое FSM-хранилище и `fsm`:

```rust,no_run
# #[cfg(feature = "sqlite")]
# async fn configure(bot: nyagram::api::Bot) -> nyagram::Result<nyagram::Nyagram> {
use nyagram::prelude::*;
use std::time::Duration;
let store = SqliteSessionStore::open("sessions.sqlite").await?;
let app = Nyagram::new(bot).session_store(store, Duration::from_secs(1800));
# Ok(app)
# }
```

Сессии переживают перезапуск, CAS и версии защищены транзакцией, SQL исполняется
в blocking pool. SQLite остаётся опциональным и не включён в обычный memory-бот.
[Контракты, ограничения и тесты хранилищ](docs/storage.md).

Feature `i18n` добавляет каталоги переводов, fallback локалей и именованные
подстановки. Стандартные сообщения доступны на русском и английском:

```rust
# #[cfg(feature = "i18n")]
# fn translations() -> nyagram::Result<()> {
use nyagram::prelude::*;
let service = LocaleService::new("en")?
    .with_json("en", r#"{"greeting":"Hello, {name}!"}"#)?;
let text = service.translate("en-US", "greeting")?.param("name", "Alice").render()?;
assert_eq!(text, "Hello, Alice!");
# Ok(())
# }
```

Подключение: `.i18n(service)`, в обработчике: `ctx.translate(key)?`.
При включённом feature язык стандартных ошибок и заголовка справки выбирается
по `User.language_code`; при отсутствии языка используется русский default.
Свой resolver и JSON-каталоги описаны в [docs/i18n.md](docs/i18n.md).

## Polling и ошибки

`run()` останавливается по Ctrl-C. `run_until(shutdown_future)` позволяет
интегрировать собственный сигнал остановки. Уже принятые обработчики дожидаются
завершения, без таймаута. `.concurrency(n)` ограничивает число принятых задач
(по умолчанию 32); ноль запрещён. Ожидание занятой сессии может задержать
следующие updates в текущем пакете.

Polling запрашивает `message`, `callback_query` и зарегистрированные типы событий, использует timeout 30s
и подтверждает пакет следующим `getUpdates` с увеличенным offset, после передачи
обработчикам. Ошибки обработчиков логируются через `tracing` и **не повторяются**;
подтверждение не привязано к успешному завершению. При сбое процесса возможны
потеря незавершённой работы и повторы неподтверждённых updates. Для надёжной
доставки приложению нужны идемпотентность и отдельное устойчивое хранилище.

Транспортные ошибки повторяются с задержкой до 30s; Telegram `retry_after`
учитывается. Ошибки API 400/401/403/404/409 завершают polling. Webhook не удаляется
автоматически. Для логов приложение должно установить свой `tracing` subscriber.

`Dispatcher::dispatch(update)` позволяет обрабатывать десериализованные updates
без polling и возвращает `Result<bool>` (`false` — маршрут не найден).
Для пользовательских ответов при ручной обработке есть
`Dispatcher::dispatch_with_feedback(update)`. По умолчанию он отправляет
подсказку при ошибках аргументов команды, уведомляет об отказе в доступе и
времени ожидания лимита, подтверждает ошибки аргументов callback через
`answerCallbackQuery`. Исходная ошибка всё равно возвращается приложению.
Если ответ отправить не удалось, ошибка доставки логируется, а исходная ошибка
сохраняется. Остальные внутренние ошибки пользователю не раскрываются.
`.error_handler(MyHandler)` позволяет заменить политику через trait
`ErrorHandler`. Polling использует этот режим автоматически.
При ручном конкурентном dispatch порядок определяется порядком получения
блокировки; polling берёт блокировки в порядке полученных updates.

## Webhook

Feature `webhook` включает axum. Регистрация в Telegram выполняется явно;
запуск сервера не вызывает `setWebhook` и не удаляет прежний webhook.
Обработчики, middleware, FSM и ошибки общие с polling.

```rust,no_run
# #[cfg(feature = "webhook")]
# async fn example() -> nyagram::Result<()> {
use nyagram::{prelude::*, webhook::WebhookConfig};
Nyagram::from_env()?
    .run_webhook("127.0.0.1:8080".parse().unwrap(),
        WebhookConfig::new("/telegram", "replace_with_a_random_secret")?)
    .await
# }
```

`run_webhook_until(listener, config, shutdown)` позволяет передать свой listener
и сигнал остановки. `webhook_router(config)` возвращает axum Router без сетевых
вызовов; задай `.bot_username(...)` для `/command@bot` при таком использовании.
Полный server lifecycle получает имя через `getMe` автоматически.

Header `X-Telegram-Bot-Api-Secret-Token` проверяется до чтения JSON.
Размер body ограничен 1 MiB, параллелизм — `.concurrency(n)` (по умолчанию 32).
Нет/неверный secret → 401, неверный JSON → 400, слишком большой body → 413,
занятые обработчики/повтор ещё выполняющегося update → 503. Пользовательские
ошибки аргументов/прав/лимитов подтверждаются 200 после попытки отправить feedback;
внутренние ошибки и panic → 500, чтобы Telegram мог повторить доставку.

Завершённые updates дедуплицируются по ID в памяти: до 1024 ID на 5 минут.
Настройки: `.deduplication(capacity, ttl)`. После истечения TTL, вытеснения из
кеша или перезапуска возможны повторы. Побочные эффекты приложения должны быть
идемпотентны: внутренний сбой после внешнего действия может привести к повтору.
При остановке сервер дожидается активных запросов. HTTP endpoint предназначен
для reverse proxy с TLS; встроенного TLS и устойчивой очереди нет.

Сервер для того же тестового бота:

```sh
TELEGRAM_BOT_TOKEN='твой_токен' NYAGRAM_WEBHOOK_SECRET='replace_with_random_ASCII_secret' \
  cargo run --features fsm,webhook --example webhook
```

Секрет в реальном запуске должен содержать только ASCII-буквы, цифры, `_`, `-`.
Инструмент `webhook_manage` поддерживает `info`, `set`, `delete`; команда `set`
читает публичный HTTPS URL из `NYAGRAM_WEBHOOK_PUBLIC_URL`, а `delete` сохраняет
неподтверждённые updates. Полная последовательность настройки, проверки и
возврата к polling — [docs/testing.md](docs/testing.md).

## Telegram API

Типы ответов и обновлений доступны в `api::objects`, запросы — в
`api::methods`. Есть короткие методы клиента, в том числе `get_me`,
редактирование текста и ответ на callback. `Context::reply` отправляет сообщение
в тот же чат/тему, без автоматической цитаты исходного сообщения.

```rust
# use nyagram::prelude::*;
# async fn example(bot: Bot) -> Result<()> {
bot.execute(SendMessage::new("Привет!".into())
    .chat_id(123_i64)
    .parse_mode("HTML")
    .disable_notification(true)).await?;
# Ok(())
# }
```

`Bot::request<T>(method, &body)` позволяет вызвать другие JSON-методы;
`TelegramMethod` — добавить свой типизированный запрос. Полный Telegram Bot API доступен напрямую через
`api::{objects,methods}` со всеми типами и методами схемы 10.4.
При этом `reference/generated/` — только ознакомительный снимок **вне сборки**, а
методы Java-паритета лежат в защищённых блоках файлов соответствующих DTO.
`multipart` включает bytes/path uploads, в том числе вложенные InputMedia.
Контекст и клиент используют общие полные DTO; неизвестные поля структур
сохраняются в `extra`, включая вложенные объекты. [Генерация и использование API](docs/api-generation.md). HTTP-клиент использует rustls, connect timeout 10s
и общий timeout 45s. Токен скрыт в `Debug` клиента и удаляется из URL транспортных
ошибок. Для локального сервера и тестов есть `Bot::with_base_url`.

Контракты реализованных методов сверялись с
[официальной документацией Telegram](https://core.telegram.org/bots/api),
включая [getUpdates](https://core.telegram.org/bots/api#getupdates),
[sendMessage](https://core.telegram.org/bots/api#sendmessage) и
[editMessageText](https://core.telegram.org/bots/api#editmessagetext).

## Структура и проверки

Одна библиотека `nyagram`, без `crates/`, `nyagram-api` и `nyagram-framework`.
Подсистемы расположены напрямую в корневом `src/`, как в оригинале:

```text
src/
  api/          # objects, methods, meta, exception
  client/
  command/
  core/registry/
  dispatcher/
  callback/
  middleware/
  security/
  fsm/          # session manager, spi, store
  exception/
  meta/
  util/
  webhook/
macros/         # только procedural macros
examples/
tests/
```

`macros/` — вспомогательный пакет `nyagram-macros`, а не отдельная runtime
подсистема. Rust требует определять procedural macros в отдельном crate,
который импортируется библиотекой
([Rust Reference](https://doc.rust-lang.org/reference/procedural-macros.html)).
Пользователь подключает только `nyagram`; `prelude` и команды запуска сохранены.
[Карта соответствия оригиналу](docs/architecture.md).
[Настройки и диагностика rust-analyzer](docs/editor.md).

```sh
cargo fmt --all --check
cargo clippy --workspace --all-features --all-targets -- -D warnings
cargo test --workspace --all-features --locked
cargo check -p nyagram --no-default-features
cargo check -p nyagram --no-default-features --features macros,fsm
cargo check -p nyagram --no-default-features --features polling
```

HTTP/polling тестам нужен доступ к loopback (127.0.0.1), внешняя сеть им не нужна.
Зависимости закреплены в `Cargo.lock`. CI проверяет форматирование, Clippy, тесты
и комбинации features.

## Проверка обновлений и документация

При запуске polling или встроенного webhook Nyagram один раз за процесс
проверяет `package.json` репозитория Rust. Если версия выше, предупреждение
попадает в журнал `tracing`. Сетевые ошибки проверки записываются на уровне
debug. Управление зависимостью остаётся за Cargo.

Проверку можно отключить через `Nyagram::check_updates(false)` или через
`check_updates = false` в TOML.

Команда `generateDocs` собирает rustdoc со всеми возможностями и сохраняет
YAML со списком публичных типов, полей, вариантов, функций и методов.
Она включает ручные методы DTO, например `Message::has_text()`.

```sh
npm run generateDocs
npm run generateDocs -- --internal
npm run generateDocs -- --output /path/to/api-rust.yaml
```

Для запуска без npm используйте `python3 tools/generate_docs.py`. Стандартные
пути вывода — `target/nyagram-docs/api.yaml` и `target/doc/nyagram/index.html`.
Режим `--internal` включает элементы `pub(crate)` и приватные объявления
в `target/nyagram-docs/internal.yaml`. Оба режима строят HTML в одном каталоге.
Экспорт считает описания элементов, параметров и возвращаемых значений отдельно.

В rustdoc параметры описываются списком под `# Параметры`, результат — под
`# Возвращаемое значение`, версия — под `# Доступность`. Для ошибок, паник
и требований безопасности используйте стандартные заголовки `# Errors`,
`# Panics`, `# Safety` с русским текстом. Проверяемые примеры оформляются
блоками Rust под `# Примеры`. Экспорт переносит эти разделы в поля YAML.
Сведения об устаревших элементах берутся из стандартного атрибута
`#[deprecated(since = "...", note = "...")]`.

Версия и репозиторий в `package.json` сверяются с `Cargo.toml`, версия Bot API
сверяется со схемой.

## Дополнительные возможности

[События, сцены, меню, middleware, multi-bot и сервисы](docs/runtime.md).
[Memory/SQLite/Redis/MariaDB и polling offset](docs/storage.md).
[Соответствие оригиналу и принятые отличия](docs/parity.md).

| Feature | Возможности |
| --- | --- |
| `macros` (default) | command, callback, bot_controller, event, menu, enum FromArgument |
| `polling` (default) | getUpdates, ограниченный параллелизм, остановка с drain |
| `full-api` | Полный API компилируется всегда; флаг включает дополнительные методы платежей, тем, контекста и reply-клавиатур |
| `multipart` | Bytes и потоковые файлы с диска, рекурсивные вложения |
| `files` | Потоковое скачивание с лимитом и атомарной заменой файла |
| `fsm` | Сессии, SessionData, сцены/Wizard, CAS и TTL |
| `sqlite`, `redis`, `mariadb` | Адаптеры сессий и polling offset |
| `i18n` | Каталоги, fallback, параметры, локализованное время |
| `validation` | Валидация аргументов и regex |
| `numbers` | BigInt/BigDecimal для аргументов произвольной точности |
| `config` | TOML/env конфигурация |
| `socks` | SOCKS-прокси для HTTP-клиента |
| `webhook` | Axum router/server, secret header, bounded dedup и лимиты |

По умолчанию новые сетевые интеграции не настраиваются. Окончательная приёмка на
реальном боте выполняется отдельно после его переноса; текущая регрессия работает
с локальными HTTP-серверами и временными хранилищами.

Проверка поведения DTO относительно исходного Java JAR и дополнительные
исправления после v5 описаны в [отчёте паритета](docs/parity-followup.md).
