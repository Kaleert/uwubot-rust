use crate::{
    api::objects::{KeyboardButton, ReplyKeyboardMarkup},
    *,
};

/// Беглый ответ сборщик клавиатуры, соответствующий рабочему процессу кнопки / строки Java.
pub struct ReplyKeyboardBuilder {
    /// Настройки клавиатуры и завершённые ряды кнопок.
    markup: ReplyKeyboardMarkup,
    /// Ряд кнопок ответной клавиатуры, который ещё заполняется.
    current_row: Vec<KeyboardButton>,
}
impl Default for ReplyKeyboardBuilder {
    fn default() -> Self {
        Self {
            markup: ReplyKeyboardMarkup::new(vec![]),
            current_row: Vec::new(),
        }
    }
}
impl ReplyKeyboardBuilder {
    /// Начинается пустая клавиатура ответа.
    ///
    /// # Возвращаемое значение
    ///
    /// Пустой построитель клавиатуры.
    pub fn new() -> Self {
        Self::default()
    }
    /// Запускает клавиатуру с пустым ответом, используя имя конструктора в стиле Java.
    ///
    /// # Возвращаемое значение
    ///
    /// Пустой построитель клавиатуры.
    pub fn create() -> Self {
        Self::new()
    }
    /// Завершает текущий ряд перед добавлением поставляемого полного ряда.
    ///
    /// # Параметры
    ///
    /// - `buttons` — кнопки в порядке отображения.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель с добавленным рядом кнопок.
    pub fn row(mut self, buttons: impl IntoIterator<Item = KeyboardButton>) -> Self {
        if !self.current_row.is_empty() {
            self.markup
                .keyboard
                .push(std::mem::take(&mut self.current_row));
        }
        self.markup.keyboard.push(buttons.into_iter().collect());
        self
    }
    /// Заканчивает текущий ряд, если он содержит кнопки.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель после завершения текущего ряда.
    pub fn next_row(mut self) -> Self {
        if !self.current_row.is_empty() {
            self.markup
                .keyboard
                .push(std::mem::take(&mut self.current_row));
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
    pub fn add(mut self, button: KeyboardButton) -> Self {
        self.current_row.push(button);
        self
    }
    /// Добавляет кнопку, которая отправляет свой текст в виде сообщения.
    ///
    /// # Параметры
    ///
    /// - `text` — подпись кнопки.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель с добавленной в текущий ряд кнопкой.
    pub fn button(self, text: impl Into<String>) -> Self {
        self.add(KeyboardButton::new(text.into()))
    }
    /// Попросите клиента изменить размер клавиатуры, чтобы она соответствовала кнопкам.
    ///
    /// # Параметры
    ///
    /// - `value` — попросить клиент уменьшить размер клавиатуры.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель клавиатуры с обновлённым свойством отображения.
    pub fn resize(mut self, value: bool) -> Self {
        self.markup.resize_keyboard = Some(value);
        self
    }
    /// Попросите клиента спрятать клавиатуру после использования.
    ///
    /// # Параметры
    ///
    /// - `value` — скрыть клавиатуру после первого использования.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель клавиатуры с обновлённым свойством отображения.
    pub fn one_time(mut self, value: bool) -> Self {
        self.markup.one_time_keyboard = Some(value);
        self
    }
    /// Попросите клиента продолжать отображать клавиатуру, когда обычная клавиатура скрыта.
    ///
    /// # Параметры
    ///
    /// - `value` — предложить клиенту постоянно показывать клавиатуру.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель клавиатуры с обновлённым свойством отображения.
    pub fn persistent(mut self, value: bool) -> Self {
        self.markup.is_persistent = Some(value);
        self
    }
    /// Устанавливает заполнитель поля ввода, показанный, когда клавиатура ответа активна.
    ///
    /// # Параметры
    ///
    /// - `text` — подсказка в поле ввода сообщения.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель клавиатуры с обновлённым свойством отображения.
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.markup.input_field_placeholder = Some(text.into());
        self
    }
    /// Цели пользователей, упомянутых в сообщении или отправителю сообщения, на которое был дан ответ.
    ///
    /// # Параметры
    ///
    /// - `value` — показывать клавиатуру только выбранным получателям.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель клавиатуры с обновлённым свойством отображения.
    pub fn selective(mut self, value: bool) -> Self {
        self.markup.selective = Some(value);
        self
    }
    /// Заканчивает последний ряд и проверяет наличие пустых рядов, пустых этикеток и негабаритного
    /// заполнителя.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовая разметка клавиатуры ответа после проверки кнопок.
    pub fn build(mut self) -> Result<ReplyKeyboardMarkup> {
        if !self.current_row.is_empty() {
            self.markup
                .keyboard
                .push(std::mem::take(&mut self.current_row));
        }
        if self
            .markup
            .input_field_placeholder
            .as_ref()
            .is_some_and(|v| v.chars().count() > 64)
        {
            return Err(Error::Configuration(
                "keyboard placeholder exceeds 64 characters".into(),
            ));
        }
        for row in &self.markup.keyboard {
            if row.is_empty() {
                return Err(Error::Configuration("keyboard row is empty".into()));
            }
            for button in row {
                if button.text.is_empty() {
                    return Err(Error::Configuration("button text is empty".into()));
                }
            }
        }
        Ok(self.markup)
    }
}
