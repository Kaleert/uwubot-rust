> Историческая проверка полученного архива v5. Последующая миграция общей модели
> описана в [api-layout-migration.md](api-layout-migration.md); замечание о двух DTO устранено.

# Проверка java-layout v5 — 16 ноября 2026

Исходник: `nyagram-rust-java-layout-v5.zip`. SHA-256: `521329bc678e48ebf15980ba752ecebb9cb2b2e9782893b6991fec1432c40f98`.
Установлено 1546 файлов из архива. Перед заменой сохранена предыдущая версия:
`/tmp/nyagram-before-v5-20261116-163153.tar.gz`.
Сборочный target и локальные настройки окружения сохранены отдельно от замены.

## Исправления после проверки

- Генератор импортировал `api::*` в публичные DTO и methods. Это смешивало
  компактные runtime-типы с полными одноимёнными типами и ломало сборку.
  Теперь DTO импортируют support-типы, методы — полные objects и support.
  Исправление внесено в генератор и воспроизводится в reference/generated.
- `Chat.is_direct_messages_chat` и `User.check_is_premium` сравнивали
  `Option<True>` с `Some(bool)`. Используется проверка присутствия литерала True;
  добавлен тест для публичных типизированных DTO.
- Новые JSON-методы Bot возвращали несовместимый тип ошибки. Они используют
  `api::Result`, как остальные методы клиента; Framework Error принимает его через `?`.
- Проверка WidgetLimits.html оставалась за full-api, хотя API-модель v5
  компилируется всегда. Это ломало сборку без default features. Условие снято;
  flate2 уже является обязательной зависимостью в исходном v5.
- Применено форматирование. Для генерируемых конструкторов и категорий сохранены
  узкие исключения Clippy too_many_arguments/module_inception. Имя add у fluent
  builders сохранено, исключение should_implement_trait ограничено этими методами.
- Исправлено ожидание HTML-теста: справка выделяет жирным путь команды,
  поэтому исходная разметка содержит `<b>/start</b> &lt;name&gt;`.
  Проверка экранирования `<name>` сохранена, формат вывода не менялся.

## Результат

- `cargo test --workspace --all-features --offline --locked`: 166 тестов прошли,
  включая doctests и новый тест True-флагов. Два Redis-теста помечены ignored
  и отдельно не запускались: в текущей среде отсутствует redis-server.
- Дополнительно запущены 9 тестов API/сервисов без default features: все прошли.
  В CI добавлен этот прогон, чтобы full-api больше не скрывал ошибку WidgetLimits.
- Clippy для всех targets/features проходит с `-D warnings`.
- Проверены 14 сборок без default features: минимальная, macros+fsm, polling,
  webhook, sqlite, i18n, full-api, multipart, files, redis, config,
  config+polling, validation и socks.
- Проверки форматирования, API layout, генератора (`--check`) и Java inventory
  проходят. Добавленные protected DTO helpers сохраняются при генерации.
- Локальные HTTP-тесты проверяют отправку запросов, multipart, webhook и сервисы.
  Реальные Telegram-боты и внешние базы не запускались.

## Сохранённые ограничения миграции

`nyagram::api::Message/User/Chat` остаются компактными runtime-моделями,
`nyagram::api::objects::Message/User/Chat` — полными типизированными DTO.
Это разные Rust-типы. Context и стандартные extractors продолжают использовать
компактные модели; полные можно декодировать через Context.decode_message /
event_data. Новая структура Java-категорий сохранена, объединение моделей
не выполнялось. Подробности — api-layout-migration.md.

Статистика RAM в benchmarks/results.json относится к предыдущей версии;
её hash исходников не совпадает с v5. В docs/memory.md это явно отмечено.
Новые измерения производительности в рамках этой проверки не проводились.
