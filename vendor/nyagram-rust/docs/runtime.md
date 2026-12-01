# Дополнительные подсистемы

Возможности подключаются Cargo features. macros и polling включены по умолчанию;
fsm, sqlite, redis, i18n, full-api, multipart, files, validation, config, socks и
webhook независимы там, где это допускает их задача. files включает multipart и
multipart; SQLite и Redis включают fsm.

Событие регистрируется `Handler::event(EventType::Poll, handler)` либо
`#[event(EventType::Poll)]`. `Event<T>` извлекает типизированный payload. Если
команда, callback или FSM уже обработали update, event-подписчики не запускаются.
Редактирование текста приходит как EditedMessage и не повторяет команду.
Fallback получает обновление, когда не найден другой маршрут.

`#[scene("signup")] impl Signup` с `#[step(1)]` и `#[step(5)]` создаёт controller
и `Signup::wizard()`. Wizard.start выбирает первый шаг, next — следующий
зарегистрированный, go_to — конкретный, finish очищает сессию. В конце next
очищает state и data атомарно. Обычные команды имеют приоритет над шагом.
`#[session_data("name")] name: String` извлекает обязательное значение, Option
делает его необязательным. Замыкание Session.transaction может повторяться при
конфликте CAS и должно быть без внешних побочных эффектов.

`#[menu(id="main", text="Выбери")] impl MainMenu` и
`#[menu_button(row=0, text="Открыть", style="primary")]` создают кнопки и callback
маршруты. Контроллер подключается `.menu(MainMenu)`. Меню доступно через
`ctx.menu("main")?` и `ctx.reply_menu("main").await?`. ID должны быть уникальными.
Paginator держит один Arc-срез и строит текущую страницу с навигацией.

`UpdateInterceptor` охватывает обработку целого update. CommandPipeline.before/
after работает в цепочке Middleware. Для выбора команд есть RoutedMiddleware с
*, ?, **; для spans — LoggingMiddleware. Context.command_meta предоставляет
описание выбранной команды без владения её обработчиком.

`GlobalExceptionHandler::on::<ApplicationError, _, _>(handler)` обрабатывает
`Error::custom(error)` по типу. `when(predicate, handler)` подходит для вариантов
framework Error. Ненайденный случай передаётся DefaultErrorHandler. Низкоуровневый
dispatch возвращает ошибку приложению; dispatch_with_feedback/polling/webhook
вызывают обработчик пользовательского ответа.

BotBuilder настраивает URL, таймауты и proxy. direct отключает прокси окружения.
Для SOCKS включается socks. ClientProvider выбирает заранее созданный shared
reqwest::Client перед каждым JSON/multipart/download запросом и получает
on_error при транспортной ошибке отправки. Не создавай новый pool на каждый
update. Nyagram.bot_provider выбирает Bot для контекста конкретного update;
MultiBot запускает несколько независимых приложений в одном runtime, либо
объединяет их webhook-router с отдельными путями и секретами.

NyagramConfig (feature config) загружает TOML. Токен задаётся полем token или
переменной окружения, указанной в token_env. Debug скрывает секреты; ошибки TOML
не печатают исходный документ. application() собирает Nyagram, затем приложение
явно добавляет handlers, providers и хранилища. Автоматического dotenv и Spring
сканирования нет.

BroadcastManager.text/copy/run потребляет адресатов лениво и держит не больше
заданного числа активных задач. Можно передать iterator из собственной базы.
Observer получает blocked и complete. Отмена прекращает выбор адресатов и
ожидание повторов; уже выполняющийся HTTP-запрос завершается с таймаутом клиента.
Повторяются только явные 429, не неопределённые сетевые ошибки отправки.

FileService скачивает через временный файл в каталоге назначения и заменяет
результат только после успешного завершения. Лимит проверяется по заголовку и по
реально принятым чанкам. PaymentService/PriceBuilder предоставляет invoices,
shipping, pre-checkout и refund; ключи платёжных провайдеров задаёт приложение.
TopicService объединяет конкурентные cache misses, обновляет cache при rename и
удалении; стандартный cache ограничен 4096 записями. ChatActionService.during
повторяет действие, пока выполняется future; start возвращает guard, drop
которого останавливает повторение без глобального реестра фоновых задач.

PollingConfig задаёт timeout_seconds, batch_limit, retry_delay_seconds и
max_backoff_seconds. Подключение: `.polling_options(options)`. В TOML это секция
[polling], когда включён polling. HTTP request timeout должен покрывать long
polling и запас времени сети. Принятые ранее Rust-defaults сохранены: 30 секунд,
100 updates в batch, backoff 1–30 секунд.

Context.reply и автоматический String-ответ используют plain text. Для Telegram
HTML укажи строкой `"HTML"` в `reply_with` или типизированном `SendMessage`. Это
позволяет выводить синтаксис команд с `<argument>` без интерпретации как HTML.

Уточнения о точных числах, restart сценария, callbacks и отмене рассылки:
[runtime-followup.md](runtime-followup.md).

Преобразование panic, приоритет ошибок и завершение фоновых действий:
[lifecycle.md](lifecycle.md).
