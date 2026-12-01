use crate::*;
/// Цитата в стиле раковины, побеги и терминатор флага `--`.
///
/// # Параметры
///
/// - `text` — исходная командная строка с аргументами.
///
/// # Возвращаемое значение
///
/// Токены аргументов в исходном порядке с учётом кавычек и экранирования.
pub fn tokenize(text: &str) -> Result<Vec<String>> {
    let mut values = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut started = false;
    for c in text.chars() {
        if escaped {
            word.push(c);
            escaped = false;
            started = true;
            continue;
        }
        if c == '\\' && quote != Some('\'') {
            escaped = true;
            started = true;
            continue;
        }
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else {
                word.push(c);
            }
        } else if c == '\'' || c == '"' {
            quote = Some(c);
            started = true;
        } else if c.is_whitespace() {
            if started {
                values.push(std::mem::take(&mut word));
                started = false;
            }
        } else {
            word.push(c);
            started = true;
        }
    }
    if escaped || quote.is_some() {
        return Err(Error::Argument("unfinished quote or escape".into()));
    }
    if started {
        values.push(word);
    }
    Ok(values)
}
