# Единая публичная модель Telegram

`nyagram::api::Message` и `nyagram::api::objects::Message` теперь один тип.
То же относится к User, Chat, Update, CallbackQuery, клавиатурам, WebhookInfo
и ResponseParameters. Контекст, экстракторы и ответы клиента используют полные
DTO из `api::objects`, расположенные по категориям оригинальной Java-библиотеки.
Запросы используют сгенерированные типы из `nyagram::api::methods`.
Для отправки текста используется `SendMessage::new(text).chat_id(chat_id)`.
Режим разметки передаётся строкой, например `"HTML"` или `"MarkdownV2"`.
Короткие методы `Bot::send_message` и `Bot::set_webhook` сохраняют свои сигнатуры.

`ctx.message()`/`user()` заимствуют модель из update. Экстракторы Message/User
возвращают клон; `Arc<Update>` разделяет исходный update без глубокого копирования.
`ctx.event_data<T>()`, `ctx.decode_message<T>()`, `Update::decode<T>()` оставлены
для пользовательских типов, поэтому явно преобразуют DTO через JSON.
Все структуры сохраняют неизвестные поля в `extra`, в том числе вложенные
поля файлов, пользователей и событий. Неизвестные enum-варианты схемы этим
механизмом не покрываются.

CallbackQuery.message имеет тип `Option<Box<MaybeInaccessibleMessage>>`.
Для недоступного сообщения (`date: 0`) доступны chat/id через union helpers;
`Context::message()` возвращает None, а edit возвращает MissingContext без HTTP.
User и chat доступны также из типизированных событий без сообщения.

При переходе с компактной модели:

- Вложенные объекты имеют Box; заимствование через `as_deref()`.
- Callback data — `Option<String>`, клавиатуры создаются через `new(rows)`.
- Булевы getter-хелперы имеют имена `check_is_premium`,
  `check_is_automatic_forward`, `check_has_protected_content`; одноимённые
  методы без `check_` используются как fluent setters.
- Необязательный литерал True означает `Option<True>`: false представляется
  отсутствующим полем. Обычные Boolean-поля по-прежнему принимают false.
- Строгие DTO требуют все обязательные поля Telegram, включая chat_instance
  callback-запроса и размеры PhotoSize. Тестовые ответы должны соблюдать схему.
- Дополнительный `extra` делает ручные struct literals менее удобными:
  используйте конструкторы обязательных полей и setters.

`reference/generated/` — чистый снимок генерации вне Cargo package.
Ручные методы DTO сохраняются в защищённых блоках файлов категорий.

Проверки: `tests/canonical_dto.rs`, `tests/api_package_layout.rs`, тесты
диспетчера, HTTP и Java-хелперов; генератор, layout audit, Java inventory,
fmt и clippy. Замеры памяти этой миграции — в [memory.md](memory.md).

В CI минимальная сборка также запускает проверки общей модели и идентичности
публичных путей импорта. Для локальной проверки без Telegram:

```sh
cargo test --workspace --all-features --offline --locked
cargo test --no-default-features --test canonical_dto --test api_package_layout --test full_api --test services --offline --locked
cargo clippy --all-targets --all-features --offline --locked -- -D warnings
python3 tools/generate_api.py --check
python3 tools/check_api_layout.py
python3 tools/audit_java_parity.py --check
```

Два интеграционных теста Redis требуют локальный redis-server и отдельно
запускаются через `python3 tools/test_redis.py`; обычный прогон их пропускает.

Результат проверки 16 ноября 2026: 173 теста с all-features прошли,
2 Redis-теста пропущены; выбранный минимальный набор — 16 успешных тестов.
Все 14 конфигураций features из CI собираются. Clippy с `-D warnings`,
rustfmt, проверка генерации, структуры API и инвентаризация 498 Java-файлов
прошли. Проверки ограничены локальным кодом и mock HTTP, без Telegram.

Последующая проверка DTO-хелперов, Redis и повторный сравнительный замер RAM:
[parity-followup.md](parity-followup.md).
