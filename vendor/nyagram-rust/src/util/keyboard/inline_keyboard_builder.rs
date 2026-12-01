use crate::api::{InlineKeyboardButton, InlineKeyboardMarkup};
use crate::*;

/// Свободный встроенный конструктор клавиатуры, совместимый с дизайном Java Nyagram.
///
/// `row([buttons])` (существующий Rust API) и `button(...).next_row()` (Java-стиль API) поддерживаются без
/// необходимости мутируемых локальных переменных.
#[derive(Default)]
pub struct InlineKeyboardBuilder {
    /// Завершённые ряды inline-клавиатуры.
    rows: Vec<Vec<InlineKeyboardButton>>,
    /// Ряд кнопок, который ещё заполняется.
    current_row: Vec<InlineKeyboardButton>,
}

impl InlineKeyboardBuilder {
    /// Начинается пустая встроенная клавиатура.
    ///
    /// # Возвращаемое значение
    ///
    /// Пустой построитель клавиатуры.
    pub fn new() -> Self {
        Self::default()
    }
    /// Запускает пустую встроенную клавиатуру с использованием имени конструктора в стиле Java.
    ///
    /// # Возвращаемое значение
    ///
    /// Пустой построитель клавиатуры.
    pub fn create() -> Self {
        Self::new()
    }

    /// Нажмите полный ряд; сначала промойте все накопленные кнопки.
    ///
    /// # Параметры
    ///
    /// - `buttons` — кнопки в порядке отображения.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель с добавленным рядом кнопок.
    pub fn row(mut self, buttons: impl IntoIterator<Item = InlineKeyboardButton>) -> Self {
        if !self.current_row.is_empty() {
            self.rows.push(std::mem::take(&mut self.current_row));
        }
        self.rows.push(buttons.into_iter().collect());
        self
    }

    /// Java Nyagram `row()` / `endRow()`. Rust не может перегружать `row()`.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель после завершения текущего ряда.
    pub fn next_row(mut self) -> Self {
        if !self.current_row.is_empty() {
            self.rows.push(std::mem::take(&mut self.current_row));
        }
        self
    }
    /// Заканчивает текущий ряд, если он содержит кнопки.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель после завершения текущего ряда.
    pub fn end_row(self) -> Self {
        self.next_row()
    }

    /// Добавляет подготовленную кнопку к текущему ряду.
    ///
    /// # Параметры
    ///
    /// - `button` — кнопка для добавления в клавиатуру.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель с добавленной в текущий ряд кнопкой.
    // Preserve the Java fluent builder vocabulary; this is not arithmetic addition.
    #[allow(clippy::should_implement_trait)]
    pub fn add(mut self, button: InlineKeyboardButton) -> Self {
        self.current_row.push(button);
        self
    }
    /// Добавляет кнопку, которая отправляет данные обратного вызова при нажатии.
    ///
    /// # Параметры
    ///
    /// - `text` — подпись кнопки.
    /// - `callback` — данные callback-запроса, отправляемые при нажатии кнопки.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель с добавленной в текущий ряд кнопкой.
    pub fn button(self, text: impl Into<String>, callback: impl Into<String>) -> Self {
        self.add(InlineKeyboardButton::callback(text, callback))
    }
    /// Добавляется кнопка, которая открывает HTTP или HTTPS URL.
    ///
    /// # Параметры
    ///
    /// - `text` — подпись кнопки.
    /// - `url` — адрес, который откроет Telegram при нажатии кнопки.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель с добавленной в текущий ряд кнопкой.
    pub fn url(self, text: impl Into<String>, url: impl Into<String>) -> Self {
        self.add(InlineKeyboardButton::new(text.into()).url(url))
    }
    /// Добавляет кнопку, которая обрабатывает значения, начинающиеся с `http://` или `https://`, в качестве
    /// ссылок и другие значения в качестве данных обратного вызова.
    ///
    /// # Параметры
    ///
    /// - `text` — подпись кнопки.
    /// - `data` — URL или данные callback, способ выбирается по содержимому.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель с добавленной в текущий ряд кнопкой.
    pub fn smart_button(self, text: impl Into<String>, data: impl Into<String>) -> Self {
        self.add(InlineKeyboardButton::smart(text, data))
    }
    /// Добавляет кнопку, которая копирует текст в буфер обмена.
    ///
    /// # Параметры
    ///
    /// - `text` — подпись кнопки.
    /// - `copy` — текст, помещаемый в буфер обмена после нажатия кнопки.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель с добавленной в текущий ряд кнопкой.
    pub fn copy_button(self, text: impl Into<String>, copy: impl Into<String>) -> Self {
        self.add(InlineKeyboardButton::copy(text, copy))
    }
    /// Добавляет кнопку обратного вызова в стиле кнопки Telegram.
    ///
    /// # Параметры
    ///
    /// - `text` — подпись кнопки.
    /// - `callback` — данные callback-запроса, отправляемые при нажатии кнопки.
    /// - `style` — стиль кнопки Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель с добавленной в текущий ряд кнопкой.
    pub fn styled_button(
        self,
        text: impl Into<String>,
        callback: impl Into<String>,
        style: impl Into<String>,
    ) -> Self {
        self.add(InlineKeyboardButton::callback(text, callback).style(style))
    }

    /// Заканчивает последний ряд и проверяет строки, действия кнопок, полезные нагрузки и стили.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовая разметка inline-клавиатуры после проверки кнопок.
    pub fn build(mut self) -> Result<InlineKeyboardMarkup> {
        if !self.current_row.is_empty() {
            self.rows.push(std::mem::take(&mut self.current_row));
        }
        for row in &self.rows {
            if row.is_empty() {
                return Err(Error::Configuration("keyboard row cannot be empty".into()));
            }
            for button in row {
                let actions = usize::from(button.callback_data.is_some())
                    + usize::from(button.url.is_some())
                    + usize::from(button.copy_text.is_some())
                    + usize::from(button.web_app.is_some())
                    + usize::from(button.login_url.is_some())
                    + usize::from(button.switch_inline_query.is_some())
                    + usize::from(button.switch_inline_query_current_chat.is_some())
                    + usize::from(button.switch_inline_query_chosen_chat.is_some())
                    + usize::from(button.callback_game.is_some())
                    + usize::from(button.pay == Some(true))
                    + usize::from(button.disabled.is_some());
                if button.text.is_empty()
                    || actions != 1
                    || button.pay == Some(false)
                    || button
                        .callback_data
                        .as_ref()
                        .is_some_and(|data| !(1..=64).contains(&data.len()))
                    || button
                        .copy_text
                        .as_ref()
                        .is_some_and(|v| !(1..=256).contains(&v.text.chars().count()))
                    || button
                        .style
                        .as_deref()
                        .is_some_and(|v| !matches!(v, "primary" | "success" | "danger"))
                {
                    return Err(Error::Configuration(
                        "invalid keyboard button text, action, style or payload".into(),
                    ));
                }
                if let Some(url) = &button.url {
                    if !matches!(reqwest::Url::parse(url), Ok(url) if matches!(url.scheme(), "http" | "https"))
                    {
                        return Err(Error::Configuration("invalid HTTP(S) button URL".into()));
                    }
                }
            }
        }
        Ok(InlineKeyboardMarkup::new(self.rows))
    }
}
