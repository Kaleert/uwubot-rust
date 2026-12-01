use crate::*;
/// Проверяет имя команды и возвращает ошибку конфигурации при нарушении формата.
///
/// # Параметры
///
/// - `path` — имя команды без начального слеша.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn validate_command(path: &str) -> Result<()> {
    if path.is_empty()
        || path.trim() != path
        || path.contains("  ")
        || path.chars().any(char::is_control)
        || path == "/"
        || (path.starts_with('/') && path.contains('@'))
    {
        return Err(Error::Registration(format!(
            "invalid command path {path:?}"
        )));
    }
    Ok(())
}

/// Метаданные команд только для чтения, разделяемые генерацией помощи и контекстами.
#[derive(Debug, Clone, Default)]
pub struct CommandRegistry {
    /// Опубликованные метаданные зарегистрированных команд.
    commands: Vec<CommandMeta>,
    /// Связь индексов обработчиков с зарегистрированными командами.
    handlers: std::collections::HashMap<usize, usize>,
}
impl CommandRegistry {
    /// Строит реестр по зарегистрированным обработчикам команд.
    ///
    /// # Параметры
    ///
    /// - `handlers` — зарегистрированные обработчики в порядке регистрации.
    ///
    /// # Возвращаемое значение
    ///
    /// Реестр команд и связей с их обработчиками.
    pub(crate) fn from_handlers(handlers: &[Handler]) -> Self {
        let mut commands: Vec<_> = handlers
            .iter()
            .filter_map(|handler| {
                let Route::Command { path, aliases } = &handler.route else {
                    return None;
                };
                Some(CommandMeta {
                    path: path.clone(),
                    aliases: aliases.clone(),
                    description: handler.description.clone(),
                    category: handler.category.clone(),
                    usage: handler.usage.clone().unwrap_or_else(|| path.clone()),
                    hidden: handler.hidden,
                    permissions: handler.permissions.clone(),
                    level: handler.level,
                })
            })
            .collect();
        commands.sort_by(|a, b| a.path.cmp(&b.path));
        let handlers = handlers
            .iter()
            .enumerate()
            .filter_map(|(id, h)| {
                let Route::Command { path, .. } = &h.route else {
                    return None;
                };
                commands
                    .iter()
                    .position(|m| m.path == *path)
                    .map(|index| (id, index))
            })
            .collect();
        Self { commands, handlers }
    }
    /// Возвращает метаданные команды для указанного обработчика.
    ///
    /// # Параметры
    ///
    /// - `id` — индекс обработчика в списке регистрации.
    ///
    /// # Возвращаемое значение
    ///
    /// Метаданные команды для индекса обработчика или `None`, если индекс не соответствует команде.
    pub(crate) fn for_handler(&self, id: usize) -> Option<&CommandMeta> {
        self.commands.get(*self.handlers.get(&id)?)
    }
    /// Возвращает зарегистрированные метаданные команд, отсортированные по командному пути.
    ///
    /// # Возвращаемое значение
    ///
    /// Срез метаданных зарегистрированных команд.
    pub fn commands(&self) -> &[CommandMeta] {
        &self.commands
    }
}
