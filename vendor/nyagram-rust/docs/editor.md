# rust-analyzer и procedural macros

`bot_controller: internal error: proc-macro map is missing error entry ...`
указывает на отсутствие загруженного expander в rust-analyzer
([соответствующая диагностика в исходниках сервера](https://rust-lang.github.io/rust-analyzer/src/hir_expand/lib.rs.html)). Последующие
ошибки `methods are not supported` у вложенных `#[command]` могут быть следствием
неразвёрнутого `#[bot_controller]`: редактор начинает анализировать атрибуты
методов отдельно. Окончательная проверка Rust-кода — сборка Cargo.

В `.vscode/settings.json` включены все features workspace, build scripts и
proc macros; анализатор получает отдельный target directory, чтобы его сборка
макросов не конкурировала с обычной сборкой бота.
[Описание этих настроек](https://rust-analyzer.github.io/book/configuration.html).

После обновления проекта:

1. Выполни `cargo check --workspace --all-features --all-targets --locked`.
2. В палитре команд VS Code выполни `rust-analyzer: Restart server`.
3. Если ошибка осталась, посмотри канал Output → rust-analyzer и актуальность
   расширения в той среде, где открыт проект (локально/WSL/SSH).

В среде агента Cargo собирает эти макросы, но бинарник rust-analyzer не
установлен. Подключения к твоему editor language server нет, поэтому исправление
его кеша не подтверждено. Настройка не скрывает macro diagnostics и не отключает
проверку настоящих ошибок в сигнатурах обработчиков.

Одна из возможных причин — несовпадение toolchain и сервера расширения.
Не задавай `rust-analyzer.server.path` на несуществующий rustup proxy:
сначала установи компонент rust-analyzer для выбранного toolchain, если
решишь использовать сервер из toolchain вместо сервера расширения.
