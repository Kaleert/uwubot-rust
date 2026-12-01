use crate::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};
/// Кэш скомпилированных регулярных выражений для проверок.
static REGEX: OnceLock<Mutex<HashMap<String, Arc<regex::Regex>>>> = OnceLock::new();
/// Общие проверки для текста, чисел и общих форматов аргументов.
pub struct Validator;
impl Validator {
    /// Проверяет инклюзивный диапазон длины, измеренный в скалярных значениях Unicode.
    ///
    /// # Параметры
    ///
    /// - `value` — строка, длина которой измеряется.
    /// - `min` — нижняя включительная граница.
    /// - `max` — верхняя включительная граница.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true`, если число скалярных значений Unicode входит в диапазон от `min` до `max`
    /// включительно.
    pub fn length(value: &str, min: usize, max: usize) -> bool {
        let count = value.chars().count();
        (min..=max).contains(&count)
    }
    /// Проверяет, находится ли конечное число в пределах включительно.
    ///
    /// # Параметры
    ///
    /// - `value` — число, которое сравнивается с границами.
    /// - `min` — нижняя включительная граница.
    /// - `max` — верхняя включительная граница.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true`, если число конечно и входит в диапазон от `min` до `max` включительно.
    pub fn range(value: f64, min: f64, max: f64) -> bool {
        value.is_finite() && min <= value && value <= max
    }
    /// Проверяет всю величину на регексе. Недействительные паттерны возвращают ошибку конфигурации.
    ///
    /// # Параметры
    ///
    /// - `value` — проверяемая строка.
    /// - `pattern` — регулярное выражение Rust.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true`, если регулярное выражение покрывает всю строку. Ошибочный шаблон
    /// возвращается как ошибка конфигурации.
    pub fn matches(value: &str, pattern: &str) -> Result<bool> {
        let cache = REGEX.get_or_init(Mutex::default);
        let regex = {
            cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(pattern)
                .cloned()
        };
        let regex = match regex {
            Some(regex) => regex,
            None => {
                let regex = Arc::new(regex::Regex::new(&format!("\\A(?:{pattern})\\z")).map_err(
                    |e| Error::Configuration(format!("invalid validation pattern: {e}")),
                )?);
                let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                if cache.len() < 256 {
                    cache.insert(pattern.into(), regex.clone());
                }
                regex
            }
        };
        Ok(regex.is_match(value))
    }
    /// Проверяет имя пользователя с дополнительным ведущим @, 5-32 буквами ASCII, цифрами или
    /// подчеркиваниями и, по крайней мере, одной незначной цифрой.
    ///
    /// # Параметры
    ///
    /// - `value` — проверяемое публичное имя пользователя.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true` для имени из 5–32 ASCII-букв, цифр и подчёркиваний, которое не состоит
    /// только из цифр. Начальный `@` игнорируется.
    pub fn username(value: &str) -> bool {
        let value = value.strip_prefix('@').unwrap_or(value);
        (5..=32).contains(&value.len())
            && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !value.chars().all(|c| c.is_ascii_digit())
    }
    /// Проверяет 2-15 цифр ASCII с дополнительным ведущим плюсом и ненулевой первой цифрой.
    ///
    /// # Параметры
    ///
    /// - `value` — проверяемая строка телефонного номера.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true` для 2–15 ASCII-цифр с ненулевой первой цифрой. Начальный плюс игнорируется.
    pub fn phone(value: &str) -> bool {
        let value = value.strip_prefix('+').unwrap_or(value);
        (2..=15).contains(&value.len())
            && !value.starts_with('0')
            && value.chars().all(|c| c.is_ascii_digit())
    }
    /// Проверьте, имеет ли HTTP, HTTPS или FTP URL имя хоста.
    ///
    /// # Параметры
    ///
    /// - `value` — проверяемый URL.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true`, если адрес имеет схему HTTP, HTTPS или FTP и содержит имя хоста.
    pub fn url(value: &str) -> bool {
        reqwest::Url::parse(value).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https" | "ftp") && url.host_str().is_some()
        })
    }
    /// Проверяет основную форму адреса электронной почты ASCII.
    ///
    /// # Параметры
    ///
    /// - `value` — проверяемый адрес электронной почты.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true`, если строка соответствует базовому шаблону адреса электронной почты ASCII.
    pub fn email(value: &str) -> bool {
        Self::matches(value, r"[A-Za-z0-9+_.-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap_or(false)
    }
}
/// Применяет ограничения аргументов обработчика к разобранным значениям.
pub trait ValidateArgument {
    /// Проверяет включительно границы длины и, при поставке, полноразмерный шаблон.
    ///
    /// # Параметры
    ///
    /// - `min` — нижняя включительная граница.
    /// - `max` — верхняя включительная граница.
    /// - `pattern` — необязательное регулярное выражение для аргумента.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
    /// возвращается как ошибка.
    fn validate_argument(&self, min: usize, max: usize, pattern: Option<&str>) -> Result<()>;
}
impl ValidateArgument for String {
    fn validate_argument(&self, min: usize, max: usize, pattern: Option<&str>) -> Result<()> {
        if !Validator::length(self, min, max) {
            return Err(Error::Argument(
                "argument length is outside its allowed range".into(),
            ));
        }
        if let Some(pattern) = pattern {
            if !Validator::matches(self, pattern)? {
                return Err(Error::Argument(
                    "argument does not match its required format".into(),
                ));
            }
        }
        Ok(())
    }
}
impl<T: ValidateArgument> ValidateArgument for Option<T> {
    fn validate_argument(&self, min: usize, max: usize, pattern: Option<&str>) -> Result<()> {
        if let Some(value) = self {
            value.validate_argument(min, max, pattern)?;
        }
        Ok(())
    }
}
impl<T: ValidateArgument> ValidateArgument for Vec<T> {
    fn validate_argument(&self, min: usize, max: usize, pattern: Option<&str>) -> Result<()> {
        for value in self {
            value.validate_argument(min, max, pattern)?;
        }
        Ok(())
    }
}
