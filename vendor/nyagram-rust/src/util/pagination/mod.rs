//! Создает пронумерованные страницы и встроенную навигацию для списков элементов.

use crate::{
    api::{InlineKeyboardButton, InlineKeyboardMarkup},
    *,
};
use std::sync::Arc;
/// Навигация и контент для одной страницы.
pub struct PageResult {
    /// Текст для отображения над клавиатурой.
    pub text: String,
    /// Кнопки элементов, по запросу, с последующей навигацией.
    pub keyboard: InlineKeyboardMarkup,
    /// Фактический номер страницы на одной основе после зажима.
    pub page: usize,
    /// Количество страниц. Пустой список представлен в виде одной страницы.
    pub total_pages: usize,
}
/// Разрезает список на страницы с данными обратного вызова `<prefix>:<page>`.
pub struct Paginator<T> {
    /// Элементы, из которых строятся страницы.
    items: Arc<[T]>,
    /// Максимальное число элементов на странице.
    size: usize,
    /// Префикс данных callback для кнопок навигации.
    prefix: String,
    /// Текст перед списком элементов страницы.
    header: String,
    /// Текст после списка элементов страницы.
    footer: String,
}
impl<T> Paginator<T> {
    /// Создает пагинатор с положительным размером страницы и префиксом обратного вызова 1–40 байт.
    ///
    /// # Параметры
    ///
    /// - `items` — элементы списка в порядке вывода.
    /// - `page_size` — число элементов на странице.
    /// - `prefix` — префикс для формирования составного ключа.
    ///
    /// # Возвращаемое значение
    ///
    /// Постраничный список с проверенными параметрами настройки.
    pub fn new(
        items: impl Into<Arc<[T]>>,
        page_size: usize,
        prefix: impl Into<String>,
    ) -> Result<Self> {
        let prefix = prefix.into();
        if page_size == 0 || prefix.is_empty() || prefix.len() > 40 {
            return Err(Error::Configuration(
                "invalid paginator page size or callback prefix".into(),
            ));
        }
        Ok(Self {
            items: items.into(),
            size: page_size,
            prefix,
            header: String::new(),
            footer: String::new(),
        })
    }
    /// Устанавливает текст, подготовленный к непустым страницам.
    ///
    /// # Параметры
    ///
    /// - `value` — заголовок перед содержимым страницы.
    ///
    /// # Возвращаемое значение
    ///
    /// Постраничный список с изменённым оформлением страницы.
    pub fn header(mut self, value: impl Into<String>) -> Self {
        self.header = value.into();
        self
    }
    /// Устанавливает текст, прилагаемый к непустым страницам.
    ///
    /// # Параметры
    ///
    /// - `value` — текст после содержимого страницы.
    ///
    /// # Возвращаемое значение
    ///
    /// Постраничный список с изменённым оформлением страницы.
    pub fn footer(mut self, value: impl Into<String>) -> Self {
        self.footer = value.into();
        self
    }
    /// Навигационные номера страниц зажимаются до ближайшей доступной страницы на одной странице с
    /// пронумерованными текстовыми элементами.
    ///
    /// # Параметры
    ///
    /// - `page` — номер запрашиваемой страницы.
    /// - `text` — функция форматирования одного элемента списка.
    ///
    /// # Возвращаемое значение
    ///
    /// Данные выбранной страницы с текстом и навигационными кнопками.
    pub fn build(&self, page: usize, text: impl Fn(&T) -> String) -> PageResult {
        if self.items.is_empty() {
            return PageResult {
                text: "Список пуст".into(),
                keyboard: InlineKeyboardMarkup::new(vec![]),
                page: 1,
                total_pages: 1,
            };
        }
        let total = self.items.len().div_ceil(self.size);
        let page = page.clamp(1, total);
        let start = (page - 1) * self.size;
        let end = start.saturating_add(self.size).min(self.items.len());
        let mut output = self.header.clone();
        for (index, item) in self.items[start..end].iter().enumerate() {
            output.push_str(&format!("{}. {}\n", start + index + 1, text(item)));
        }
        output.push_str(&self.footer);
        let mut navigation = Vec::new();
        if page > 1 {
            navigation.push(InlineKeyboardButton::callback(
                "⬅️",
                format!("{}:{}", self.prefix, page - 1),
            ));
        }
        if page < total {
            navigation.push(InlineKeyboardButton::callback(
                "➡️",
                format!("{}:{}", self.prefix, page + 1),
            ));
        }
        PageResult {
            text: output,
            keyboard: InlineKeyboardMarkup::new(if navigation.is_empty() {
                vec![]
            } else {
                vec![navigation]
            }),
            page,
            total_pages: total,
        }
    }
    /// Отображает каждый видимый элемент на своей собственной строке кнопок, за которой следует навигация.
    ///
    /// # Параметры
    ///
    /// - `page` — номер запрашиваемой страницы.
    /// - `button` — функция создания кнопки для одного элемента списка.
    ///
    /// # Возвращаемое значение
    ///
    /// Данные выбранной страницы с текстом и навигационными кнопками.
    pub fn buttons(&self, page: usize, button: impl Fn(&T) -> InlineKeyboardButton) -> PageResult {
        let mut result = self.build(page, |_| String::new());
        if self.items.is_empty() {
            return result;
        }
        result.text = format!("{}{}", self.header, self.footer);
        let start = (result.page - 1) * self.size;
        let end = start.saturating_add(self.size).min(self.items.len());
        let mut rows: Vec<_> = self.items[start..end]
            .iter()
            .map(|item| vec![button(item)])
            .collect();
        rows.append(&mut result.keyboard.inline_keyboard);
        result.keyboard.inline_keyboard = rows;
        result
    }
}
