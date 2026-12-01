/// Исходный текст для Telegram HTML в режиме разбора.
///
/// # Параметры
///
/// - `text` — исходный текст для формирования разметки сообщения.
///
/// # Возвращаемое значение
///
/// Строка с HTML-экранированием специальных символов.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}
/// Исключает текст для использования в сообщении MarkdownV2.
///
/// # Параметры
///
/// - `text` — исходный текст для формирования разметки сообщения.
///
/// # Возвращаемое значение
///
/// Строка с экранированием специальных символов MarkdownV2.
pub fn escape_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "_*[]()~`>#+-=|{}.!\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
/// Создает ссылку HTML с ускользающим атрибутом метки и URL.
///
/// # Параметры
///
/// - `text` — видимая подпись ссылки.
/// - `url` — целевой адрес ссылки.
///
/// # Возвращаемое значение
///
/// HTML-ссылка с экранированными подписью и адресом.
pub fn link(text: &str, url: &str) -> String {
    format!("<a href=\"{}\">{}</a>", escape_html(url), escape_html(text))
}
/// Создает упоминание HTML, связанное с числовым идентификатором пользователя Telegram.
///
/// # Параметры
///
/// - `name` — видимая подпись упоминания.
/// - `user_id` — числовой идентификатор пользователя Telegram.
///
/// # Возвращаемое значение
///
/// HTML-упоминание пользователя Telegram.
pub fn mention(name: &str, user_id: i64) -> String {
    link(name, &format!("tg://user?id={user_id}"))
}
/// Оформляет строку как встроенный фрагмент кода в HTML.
///
/// # Параметры
///
/// - `text` — исходный текст для формирования разметки сообщения.
///
/// # Возвращаемое значение
///
/// HTML-фрагмент с экранированным текстом внутри тега `code`.
pub fn code(text: &str) -> String {
    format!("<code>{}</code>", escape_html(text))
}
/// Оформляет строку как цитату в HTML.
///
/// # Параметры
///
/// - `text` — исходный текст для формирования разметки сообщения.
///
/// # Возвращаемое значение
///
/// HTML-цитата с экранированным текстом.
pub fn blockquote(text: &str) -> String {
    format!("<blockquote>{}</blockquote>", escape_html(text))
}
/// Оформляет строку как сворачиваемую цитату в HTML.
///
/// # Параметры
///
/// - `text` — исходный текст для формирования разметки сообщения.
///
/// # Возвращаемое значение
///
/// Сворачиваемая HTML-цитата с экранированным текстом.
pub fn expandable_blockquote(text: &str) -> String {
    format!("<blockquote expandable>{}</blockquote>", escape_html(text))
}
