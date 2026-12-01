# Паритет с Java Nyagram 1.2.4

Сверено с локальным исходником Java, а не только с описанием README.
Инвентаризация всех 498 Java-файлов и их SHA-256 находится в
`schema/java-parity.json`. Проверка: `python3 tools/audit_java_parity.py --check`.
Для сверки с изменившимся оригиналом добавляется `--java-root /путь/к/nyagram`.
Ссылка на подсистему в этой карте означает соответствие ответственности;
она сама по себе не доказывает совпадение каждого граничного случая.

| Подсистема оригинала | Реализация Rust | Проверки |
| --- | --- | --- |
| API objects/methods | Все 134 endpoint из Java; полный официальный API 10.4: 425 типов схемы, включая InputFile, и 193 метода | `full_api`, `api_http`, воспроизводимость генератора |
| HTTP client / multipart | Общий reqwest pool, JSON, вложенные файлы, поток с диска, выбор клиента перед каждым запросом, HTTP/SOCKS-прокси | `api_http`, `service_http` |
| Commands / controllers | Макросы и ручные Handler, префикс контроллера, текстовые триггеры, алиасы, longest match, регистронезависимые пути | `command_parity`, `controllers`, `dispatch` |
| Argument resolvers | Числа, строки, bool, enum derive, составной Duration, бесконечность для Option, flags, optional/rest, custom FromContext | `command_parity`, `dispatch` |
| CommandResult / processor | Возврат (), Result, String, CommandResult, Option или Reply с типизированным API-методом | `command_parity`; HTTP-ответы через тот же Bot |
| Callback registry / variables | Встроенные в строку переменные, непустые UTF-8 значения с разделителями, типизированное извлечение, проверка пересечений маршрутов | `command_parity`, `dispatch`, unit-тесты parser |
| Event registry / dispatcher | Все типы Update из схемы, несколько подписчиков, typed Event<T>, fallback; ошибка одного подписчика не пропускает остальных | `events_pipeline` |
| Update interceptors / pipeline | pre/post, обратный порядок завершения, остановка, сохранение первичной ошибки | `events_pipeline` |
| Middleware / logging | Next, командные метаданные, маршруты с *, ?, **, tracing spans | `dispatch`, `events_pipeline`, unit-тесты routed |
| Permissions / levels / limits | Явные providers, скрытые команды, denied action, token bucket по пользователю/чату/паре/глобально | `access`, `services`, `controllers` |
| Exception advice | ErrorHandler, GlobalExceptionHandler с typed custom errors и стандартным fallback | `feedback`, `services` |
| FSM / SessionData / Wizard | CAS, TTL, state/data, атомарная transaction, внедрение данных, сцены с произвольными номерами шагов | `sessions`, `session_store`, `ui_wizard`, `command_parity` |
| Session stores | Memory, SQLite, Redis, MariaDB/MySQL; уникальная версия после удаления/TTL | `session_store`, `sqlite_session_store`, отдельные прогоны Redis и MariaDB |
| Polling / concurrency | Ограниченное число задач, sequential/concurrent, выбор области сериализации, backoff, drain при остановке | `polling`, `command_parity` |
| BotStateRepository | Memory, SQLite, Redis, MariaDB/MySQL; возобновление polling с сохранённого ID | `services`, `redis_session_store`, `mariadb_store` |
| UI / keyboards / pagination | Menu registry и макросы, строки/стили кнопок, callback/url/copy, reply keyboard builder, страницы без копирования всего набора | `ui_wizard` |
| i18n / TimeUtil | RU/EN, JSON-каталоги, fallback, параметры, форматирование длительности и plural forms | `i18n`, `services` |
| Broadcast | Ленивый iterator адресатов, ограниченный JoinSet, rate, retry для 429, отмена, copy, blocked/complete observer | `service_http` |
| Files / payments / topics / actions | Потоковое атомарное скачивание с лимитом, invoices/shipping/refunds, создание/редактирование/закрытие/удаление тем, typing guard | `service_http`, `services`; запросы используют общий типизированный клиент |
| Config / bot context / multi-bot | TOML, env, shared State, выбор Bot по update, выбор HTTP-клиента на запрос, независимые multi-bot polling и webhook | `services`, `service_http` |
| Webhook lifecycle | Header secret, лимиты, bounded TTL dedup, явные set/delete/info, graceful shutdown | `webhook`, `api_http` |
| Validation / text utilities | Length/range/regex, username/email/phone/url, HTML/Markdown escaping, ссылки, service-message detection, zlib-лимиты виджетов | `services`, типизированные request validators |

## Отличия, принятые для Rust

Spring beans, reflection, thread-local token/proxy/MDC заменены явной регистрацией,
макросами, shared State/Context и tracing. Сервисы не создают отдельный JVM-подобный
контейнер. Tokio runtime принадлежит приложению. Порядок middleware задаётся
порядком добавления; автоматического сканирования аннотаций нет.

По умолчанию команды одного пользователя сериализуются между чатами, как в Java.
`ConcurrencyScope` позволяет выбрать chat, user-in-chat или concurrent. Режим
`ExecutionMode::Concurrent` задаётся отдельно команде/callback. Он не отменяет
общий лимит задач polling/webhook.

Сессии прежнего Rust API по умолчанию разделены по `(chat_id, user_id)`.
Для поведения Java, где ключом служит пользователь, есть
`.session_scope(nyagram::fsm::SessionScope::User)`. Выбор scope должен быть
одинаковым у всех процессов, использующих одно хранилище. При смене scope нужна
явная миграция ключей; автоматического переноса существующих данных нет.

Лимит по умолчанию действует на пользователя во всех чатах. Корзина хранит число
токенов и время, а не отдельную запись на каждый вызов. В отличие от округления
Java сохраняется дробное пополнение. Лимиты локальны процессу, как в оригинале.

Защищённые команды требуют явно подключённых providers. Пересекающиеся callback
шаблоны и повторные команды считаются ошибкой регистрации. Ban соответствует
базовому Java-поведению: уведомление и лог; настоящий бан задаёт приложение.

Контекст и клиент используют общие полные DTO из `api::objects`. Неизвестные
поля структур сохраняются в `extra`, включая вложенные события. Заимствованные
`Context::message`/`user` не преобразуют DTO в JSON; owned-extractors клонируют их.
`Update::decode`, `Context::event_data`/`decode_message` поддерживают свои типы.

Регистрация webhook и изменение внешней инфраструктуры выполняются явно.
MultiBot получает отдельные Nyagram-приложения и пути с отдельными секретами;
токен не требуется помещать в URL входящего webhook. Внешние операции в ходе
разработки не выполнялись.

## Контракты при миграции

| Java 1.2.4 | Контракт Rust |
| --- | --- |
| `StarBalance.balance` | Использовать `StarAmount` и его поля `amount` и `nanostar_amount`. При переносе сохранённых значений явно определить исходную единицу. |
| `KeyboardButtonRequestUser`, поле `request_user` | Создавать кнопку с `KeyboardButtonRequestUsers` и полем `request_users`. |
| `InputRichBlockHeading`, тег `heading` | Создавать `InputRichBlockSectionHeading` с типизированным `RichText`. В JSON сохраняется тег `heading`. |
| `NyagramUpdateChecker` | При запуске polling или встроенного webhook Rust в фоне сверяет свою версию с `package.json` репозитория Rust. Версия зависимости обновляется через Cargo. |
| `getStarTransactions` как список | Читать `StarTransactions.transactions` из объекта ответа. |
| `answerGuestQuery` с `text` | Передавать типизированный `InlineQueryResult` в поле `result`. |

Сверка запросов `python3 tools/audit_java_requests.py --java-root ../nyagram`
проверяет все 134 декларации. Флаг `--json` показывает Java/Rust-пути, различия
в объявленных JSON-полях, тип ответа и наличие тела валидатора для каждого
метода. Она проверяет декларации, а граничные случаи выполняют тесты
`request_validation` и `api_http`.

Перенос настроек и сохранённого offset описан в [хранилищах](storage.md).
Для приёмки с реальным ботом есть [набор сценариев](testing.md).

## Дополнительная проверка поведения

После миграции v5 перенесены недостающие DTO-хелперы и исправлены найденные
расхождения. Есть аудит 191 Java-хелпера, 74 случая с результатами исходного JAR,
отдельные проверки Redis и освобождения кэшей. Подробности и границы проверки:
[parity-followup.md](parity-followup.md).

## DX-паритет, дополнительный этап

Java-хелперы находятся в защищённых блоках полных Telegram DTO. Генератор
сохраняет эти блоки при обновлении полей схемы:

- `User`: `full_name`, `mention`, `html_link`, `deep_link`, `check_is_premium`.
- `Chat`: предикаты типа, `display_name`, forum/direct-message flags.
- `Message`: `text_or_caption`, flags, контент, `best_photo`, file ID,
  `is_command` / `command` / `command_args` с правильными UTF-16 offsets.
- `Context`: `reply_html`, `reply_markdown`, `reply_keyboard`,
  `text_or_caption`, `delete_current_message`, callback toast.
- `Bot`: короткие JSON-only методы (`delete_message`, `copy_message`,
  `forward_message`, `send_chat_action`, pin/unpin/reaction,
  `send_*_by_id`); загрузка **локальных** файлов остаётся в full-api/multipart.
- `InlineKeyboardBuilder` и `ReplyKeyboardBuilder`: Java-подобные
  `.button(...).end_row()` / `.next_row()` / `.create()`, прежнее `.row([...])`
  сохранено. Rust не поддерживает перегрузку `row()` по числу аргументов.
- `HelpGenerator::generate_html` и `format_html`: HTML-справка с экранированием.

Добавлены интеграционные тесты `tests/java_dto_helpers.rs` и HTTP-проверки.
Не переписана архитектура proc macros, генератор Bot API и существующий публичный
crate API — новые хелперы добавлены без удаления предыдущих методов.

**Ограничение проверки:** исходная версия Java представлена подробной картой
`schema/java-parity.json` (498 файлов). Соответствие подсистемы не является
построчным переносом каждого Java-файла. Полный поведенческий паритет всех
граничных случаев проверяется отдельно. Для 76 случаев DTO ожидаемые
результаты получены запуском оригинального Java JAR, включая `Message.hasText()`
и `hasCaption()`. Подробности — [parity-followup.md](parity-followup.md).

Следующий этап: [парсеры, callbacks, FSM и сервисы](runtime-followup.md).

Проверка ошибок и сервисных операций: [lifecycle.md](lifecycle.md).
