use crate::*;

/// Перечисляет и форматирует команды, доступные запрашивающему пользователю.
pub struct HelpGenerator;
impl HelpGenerator {
    /// Возвращает видимые, описанные команды, чьи проверки доступа проходят.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Команды, доступные в текущем чате текущему пользователю.
    pub async fn commands(ctx: &Context) -> Result<Vec<CommandMeta>> {
        let mut visible = Vec::new();
        for meta in ctx.registry.commands() {
            if meta.hidden || meta.description.is_empty() {
                continue;
            }
            match ctx.access.check(ctx, &meta.permissions, meta.level).await {
                Ok(()) => visible.push(meta.clone()),
                Err(Error::PermissionDenied(_) | Error::LevelDenied) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(visible)
    }
    /// Форматы доступны как простой текст с локализованным заголовком.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Текст справки для команд, доступных в текущем контексте.
    pub async fn generate(ctx: &Context) -> Result<String> {
        let mut text = format!("{}\n", Self::heading(ctx)?);
        for meta in Self::commands(ctx).await? {
            text.push('\n');
            text.push_str(&meta.usage);
            if !meta.aliases.is_empty() {
                text.push_str(&format!(" ({})", meta.aliases.join(", ")));
            }
            text.push('\n');
            text.push_str(&meta.description);
            text.push('\n');
        }
        Ok(text)
    }

    /// Заголовок списка доступных команд.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Локализованный заголовок справки.
    fn heading(ctx: &Context) -> Result<String> {
        #[cfg(feature = "i18n")]
        {
            ctx.translate("help.title")?.render()
        }
        #[cfg(not(feature = "i18n"))]
        {
            let _ = ctx;
            Ok("Доступные команды:".into())
        }
    }

    /// Формирует HTML-справку с учётом прав доступа.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// HTML-справка для команд, доступных в текущем контексте.
    pub async fn generate_html(ctx: &Context) -> Result<String> {
        let commands = Self::commands(ctx).await?;
        #[cfg(feature = "i18n")]
        {
            Ok(Self::format_html_with_heading(
                &commands,
                &Self::heading(ctx)?,
            ))
        }
        #[cfg(not(feature = "i18n"))]
        {
            Ok(Self::format_html(&commands))
        }
    }

    /// Видимые форматы, описанные команды с оригинальным русским заголовком HTML.
    ///
    /// # Параметры
    ///
    /// - `commands` — метаданные команд, включаемых в справку.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовая HTML-справка для переданного списка команд.
    pub fn format_html(commands: &[CommandMeta]) -> String {
        Self::format_html_with_heading(commands, "Доступные команды")
    }

    /// Формирует HTML-справку с заданным заголовком.
    ///
    /// # Параметры
    ///
    /// - `commands` — метаданные команд, включаемых в справку.
    /// - `heading` — заголовок списка доступных команд.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовая HTML-справка для переданного списка команд.
    fn format_html_with_heading(commands: &[CommandMeta], heading: &str) -> String {
        use crate::util::text_util::escape_html;
        let mut visible: Vec<_> = commands
            .iter()
            .filter(|c| !c.hidden && !c.description.is_empty())
            .collect();
        visible.sort_by(|a, b| a.path.cmp(&b.path));
        let mut out = format!("<b>{}</b>\n\n", escape_html(heading));
        for command in visible {
            out.push_str("<b>");
            out.push_str(&escape_html(&command.path));
            out.push_str("</b>");
            if let Some(rest) = command.usage.strip_prefix(&command.path) {
                if !rest.is_empty() {
                    out.push_str(&escape_html(rest));
                }
            }
            if !command.aliases.is_empty() {
                out.push_str(" <i>(");
                out.push_str(
                    &command
                        .aliases
                        .iter()
                        .map(|alias| escape_html(alias))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                out.push_str(")</i>");
            }
            out.push_str("\n   ");
            out.push_str(&escape_html(&command.description));
            out.push_str("\n\n");
        }
        out
    }

    /// Простые текстовые страницы ниже предела сообщения Telegram, разделенные на символы Unicode.
    ///
    /// # Параметры
    ///
    /// - `text` — готовый HTML-текст справки.
    ///
    /// # Возвращаемое значение
    ///
    /// Фрагменты HTML-справки, подготовленные для последовательной отправки в Telegram.
    pub fn pages(text: &str) -> Vec<String> {
        let mut pages = Vec::new();
        let mut page = String::new();
        let mut units = 0;
        for c in text.chars() {
            let size = c.len_utf16();
            if units + size > 3500 {
                pages.push(std::mem::take(&mut page));
                units = 0;
            }
            page.push(c);
            units += size;
        }
        if !page.is_empty() {
            pages.push(page);
        }
        pages
    }
}
