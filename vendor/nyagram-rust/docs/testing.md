# Внутренние проверки и приёмка

На этапе переноса используются локальные проверки без реального Telegram:

```sh
cargo test --workspace --all-features --locked
cargo clippy --workspace --all-features --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings -D missing-docs" cargo doc --workspace --all-features --no-deps --locked
RUSTDOCFLAGS="-D warnings -D missing-docs" cargo doc -p nyagram --no-default-features --no-deps --locked
python3 tools/generate_api.py --check
python3 tools/audit_java_parity.py --check
python3 tools/test_redis.py --server /путь/redis-server
```

Обычный `cargo test` пропускает Redis-тесты, которым нужен отдельный сервер.
Последняя команда поднимает временный Redis на Unix-сокете без TCP и проверяет
конкурирующие записи, срок жизни сессий, переполнение TTL и изоляцию polling offset.
Миграция конкретного бота и его окончательный прогон выполняются отдельно.

## Чеклист имеющегося примера controller

Используй прежний тестовый Telegram-бот. Останови предыдущий процесс и запусти
пример с FSM. Токен читается из окружения; `.env` автоматически не загружается.

```sh
TELEGRAM_BOT_TOKEN='твой_токен' cargo run -p nyagram --features fsm --example controller
```

| Проверка | Ожидаемое поведение |
| --- | --- |
| `/start`, `/hello` | Приветствие, растущий счётчик визитов и кнопка профиля |
| Кнопка «Мой профиль» | Сообщение редактируется; индикатор ожидания исчезает |
| `/greet "Вася Пупкин" -l` | Приветствие заглавными буквами |
| `/greet`; `/greet Вася Пупкин`; `/greet "Вася` | Ответ с `/greet <name> [-l]`, затем бот продолжает работать |
| `/whoami` | Твой Telegram ID и уровень 0, если администратор не настроен |
| `/help` | Список с синтаксисом, описаниями, алиасами; `/admin`, `/level`, `/hidden`, `/denied` отсутствуют для обычного пользователя |
| `/hidden` | Работает напрямую, оставаясь скрытой из `/help` |
| `/denied`, `/admin`, `/level` | «Недостаточно прав для этого действия.» при обычном уровне 0 |
| Три быстрых `/limited` | Первые два разрешены, третий сообщает время ожидания; через 10 секунд снова работает |
| `/badbutton`, затем её кнопка | Уведомление «Некорректные данные кнопки. Откройте меню заново.»; индикатор исчезает |
| `/register`, затем имя | Запрос возраста |
| `abc`, `0`, `121` на шаге возраста | Просьба ввести число 1–120, состояние не меняется |
| `25`, затем `/status` | Completed, введённое имя и возраст |
| `/cancel`, затем `/status` | Состояние и данные пусты |
| `/register`, затем `/cancel` | Диалог отменяется, обычный текст больше не обрабатывается как имя |
| Другой пользователь или другой чат | Независимые FSM-данные; лимит пользователя общий между чатами |
| Ctrl-C | Процесс корректно завершает уже принятые обработчики |

Положительная проверка доступа: возьми ID из `/whoami` и перезапусти с ним:

```sh
TELEGRAM_BOT_TOKEN='твой_токен' NYAGRAM_ADMIN_ID='твой_числовой_ID' \
  cargo run -p nyagram --features fsm --example controller
```

Теперь `/whoami` показывает уровень 10, `/admin` и `/level` работают и
появляются в `/help`. `/denied` остаётся закрытой, `/hidden` остаётся скрытой.
Администратор определяется только конфигурацией процесса, команды выдачи
себе прав в примере нет. После перезапуска memory FSM и счётчики очищаются.

Автоматические проверки:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-features --all-targets --locked -- -D warnings
cargo test --workspace --all-features --locked
cargo check -p nyagram --no-default-features --locked
cargo check -p nyagram --no-default-features --features macros,fsm --all-targets --locked
cargo check -p nyagram --no-default-features --features polling --locked
```

`tests/controller_bot.rs` использует тот же код приложения из примера и
проверяет полный диалог через локальный HTTP mock Telegram. Тестам не нужен
реальный токен, но нужен доступ к 127.0.0.1.

### Приёмка через polling в Telegram

20 ноября 2026 года на тестовом боте проверены команды `/start` и `/help`,
кнопка «Мой профиль» и диалог `/register`. Ввод вне диапазона отклонялся,
возраст 120 принимался, а `/status` показывал состояние `Completed` и
сохранённые данные. После `/cancel` повторный `/status` показал пустое
состояние и пустые поля. Контроллер завершился по Ctrl-C с кодом 0.

## Новая структура и SessionStore

`crates/` удалён: библиотека теперь находится в корневом `src/`, примеры в
`examples/`, тесты в `tests/`, а вспомогательный proc-macro пакет — в `macros/`.
Команды запуска и импорт `nyagram::prelude::*` остались прежними.
Для FSM повтори обычную регистрацию, `/status`, `/cancel`, регистрацию заново.
Новый `SessionStore` и конфликтующие записи проверяет `tests/session_store.rs`.
API очистки теперь `session.clear().await?`: ошибка backend не теряется.

## Webhook: сначала локальная проверка, затем Telegram

Останови polling. Сервер использует тот же код приложения и те же команды:

```sh
export TELEGRAM_BOT_TOKEN='твой_токен'
export NYAGRAM_WEBHOOK_SECRET='replace_with_random_ASCII_secret'
cargo run --features fsm,webhook --example webhook
```

По умолчанию он слушает `127.0.0.1:8080`, путь `/telegram`.
`NYAGRAM_LISTEN` позволяет изменить адрес; `NYAGRAM_ADMIN_ID` действует как раньше.
В отдельном терминале выставь те же `TELEGRAM_BOT_TOKEN` и
`NYAGRAM_WEBHOOK_SECRET`, затем проверь endpoint:

```sh
export TELEGRAM_BOT_TOKEN='твой_токен'
export NYAGRAM_WEBHOOK_SECRET='replace_with_random_ASCII_secret'
# Нет secret → 401, команда не выполняется.
curl -i -X POST http://127.0.0.1:8080/telegram -d '{}'
# Верный secret и корректный unsupported update → 200 без сообщения в Telegram.
curl -i http://127.0.0.1:8080/telegram \
  -H 'Content-Type: application/json' \
  -H "X-Telegram-Bot-Api-Secret-Token: $NYAGRAM_WEBHOOK_SECRET" \
  -d '{"update_id":1}'
# Верный secret и неверный JSON → 400.
curl -i http://127.0.0.1:8080/telegram \
  -H "X-Telegram-Bot-Api-Secret-Token: $NYAGRAM_WEBHOOK_SECRET" \
  -d 'not-json'
```

Для реальной доставки Telegram настрой публичный HTTPS reverse proxy на этот
endpoint, затем явно зарегистрируй URL (секрет в сервере и регистрации должен
совпадать):

```sh
export NYAGRAM_WEBHOOK_PUBLIC_URL='https://твой-домен/telegram'
cargo run --example webhook_manage -- set
cargo run --example webhook_manage -- info
```

Повтори в том же боте `/help`, `/greet`, кнопку профиля, `/limited`, регистрацию
и отмену. После Ctrl-C webhook-сервера проверь `info`: URL остаётся
зарегистрированным, а Telegram может показывать ошибку доставки — сервер не
удаляет webhook автоматически.

Возврат к polling сохраняет pending updates:

```sh
cargo run --example webhook_manage -- delete
cargo run --features fsm --example controller
```

`tests/webhook.rs` автоматически проверяет secret, JSON/body limits,
дедупликацию, повтор при внутренней ошибке/panic, предел параллелизма и drain
активных запросов при остановке. Публичный HTTPS endpoint не развёртывается
этими тестами.
