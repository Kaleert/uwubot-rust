//! Макет меню, дисплей и поиск по идентификатору меню.

use crate::{
    api::{methods::SendMessage, InlineKeyboardButton, InlineKeyboardMarkup},
    *,
};
use std::{collections::BTreeMap, sync::Arc};
/// Сообщение и встроенная клавиатура со стабильным префиксом обратного вызова.
#[derive(Clone)]
pub struct Menu {
    /// Идентификатор, закодированный в данных обратного вызова под `ui:<id>:`.
    pub id: String,
    /// Текст, отправленный вместе с клавиатурой.
    pub text: String,
    /// Кнопки сгруппированы в порядке отображения.
    pub keyboard: InlineKeyboardMarkup,
}
impl Menu {
    /// Создает меню из кортежей, содержащих номер строки, этикетку и действие обратного вызова.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор зарегистрированного или создаваемого меню.
    /// - `text` — текст, который отправляется вместе с меню.
    /// - `buttons` — кнопки в порядке отображения.
    ///
    /// # Возвращаемое значение
    ///
    /// Меню с готовым текстом и inline-клавиатурой.
    pub fn new(
        id: impl Into<String>,
        text: impl Into<String>,
        buttons: Vec<(u32, String, String)>,
    ) -> Result<Self> {
        Self::styled(
            id,
            text,
            buttons
                .into_iter()
                .map(|(r, t, a)| (r, t, a, None))
                .collect(),
        )
    }
    /// Создает меню с дополнительными стилями Telegram на отдельных кнопках.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор зарегистрированного или создаваемого меню.
    /// - `text` — текст, который отправляется вместе с меню.
    /// - `buttons` — кнопки в порядке отображения.
    ///
    /// # Возвращаемое значение
    ///
    /// Меню с готовым текстом и inline-клавиатурой.
    pub fn styled(
        id: impl Into<String>,
        text: impl Into<String>,
        buttons: Vec<(u32, String, String, Option<String>)>,
    ) -> Result<Self> {
        let id = id.into();
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(Error::Registration("invalid menu ID".into()));
        }
        let mut rows: BTreeMap<u32, Vec<InlineKeyboardButton>> = BTreeMap::new();
        for (row, text, action, style) in buttons {
            let data = format!("ui:{id}:{action}");
            if data.len() > 64 || text.is_empty() {
                return Err(Error::Registration("invalid menu button".into()));
            }
            if style
                .as_deref()
                .is_some_and(|s| !matches!(s, "primary" | "success" | "danger"))
            {
                return Err(Error::Registration("invalid button style".into()));
            }
            let mut button = InlineKeyboardButton::callback(text, data);
            button.style = style;
            rows.entry(row).or_default().push(button);
        }
        Ok(Self {
            id,
            text: text.into(),
            keyboard: InlineKeyboardMarkup::new(rows.into_values().collect()),
        })
    }
    /// Отправляет меню в текущий чат и сохраняет текущую тему, если она присутствует.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после отправки меню в текущий чат.
    pub async fn reply(&self, ctx: &Context) -> Result<()> {
        let mut request = SendMessage::new(self.text.clone())
            .chat_id(ctx.chat_id()?)
            .reply_markup(self.keyboard.clone());
        if let Some(topic) = ctx.topic_id() {
            request = request.message_thread_id(topic);
        }
        ctx.bot.execute(request).await?;
        Ok(())
    }
}
/// Контроллер, который предоставляет меню и его обработчики обратного вызова.
pub trait MenuController: BotController {
    /// Создайте меню для регистрации.
    ///
    /// # Возвращаемое значение
    ///
    /// Меню с готовым текстом и inline-клавиатурой.
    fn menu(&self) -> Result<Menu>;
}
/// Реестр меню, проиндексированный по их идентификатору обратного вызова.
#[derive(Default)]
pub struct UIRegistry {
    /// Зарегистрированные меню по именам.
    menus: BTreeMap<String, Arc<Menu>>,
}
impl UIRegistry {
    /// Зарегистрируйте меню один раз. Двойные идентификаторы возвращают регистрационную ошибку.
    ///
    /// # Параметры
    ///
    /// - `menu` — меню, которое нужно зарегистрировать.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после регистрации. Повторный идентификатор даёт ошибку.
    pub fn register(&mut self, menu: Menu) -> Result<()> {
        if self.menus.contains_key(&menu.id) {
            return Err(Error::Registration(format!("duplicate menu {}", menu.id)));
        }
        self.menus.insert(menu.id.clone(), Arc::new(menu));
        Ok(())
    }
    /// Возвращает ссылку на зарегистрированное меню через общую ручку.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор зарегистрированного или создаваемого меню.
    ///
    /// # Возвращаемое значение
    ///
    /// Общая ссылка на зарегистрированное меню.
    pub fn menu(&self, id: &str) -> Result<Arc<Menu>> {
        self.menus
            .get(id)
            .cloned()
            .ok_or_else(|| Error::Configuration(format!("unknown menu {id}")))
    }
}
