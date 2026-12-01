use crate::{Error, Result};
use std::time::Duration;

/// Преобразует один токен команды в параметр обработчика.
pub trait FromArgument: Sized {
    /// Разбирает обязательный токен аргумента.
    ///
    /// # Параметры
    ///
    /// - `value` — отдельный токен командной строки.
    ///
    /// # Возвращаемое значение
    ///
    /// Разобранное значение аргумента в запрошенном типе.
    fn from_argument(value: &str) -> Result<Self>;
    /// Парсирует необязательный токен. Реализации могут распознавать явное отсутствие.
    ///
    /// # Параметры
    ///
    /// - `value` — отдельный токен командной строки.
    ///
    /// # Возвращаемое значение
    ///
    /// Разобранное значение либо `None`, если реализация распознала явное отсутствие.
    fn from_optional_argument(value: &str) -> Result<Option<Self>> {
        Self::from_argument(value).map(Some)
    }
}
/// Реализует извлечение скалярного аргумента через разбор строки.
macro_rules! scalar {
    ($($ty:ty),*) => {$(impl FromArgument for $ty {
        fn from_argument(value: &str) -> Result<Self> { value.parse().map_err(|_| Error::Argument(format!("expected {}, got {value:?}", stringify!($ty)))) }
    })*};
}
scalar!(String, i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);
impl FromArgument for bool {
    fn from_argument(value: &str) -> Result<Self> {
        match value.trim().to_lowercase().as_str() {
            "true" | "1" | "yes" | "y" | "+" | "on" | "да" => Ok(true),
            "false" | "0" | "no" | "n" | "-" | "off" | "нет" => Ok(false),
            _ => Err(Error::Argument(format!("expected bool, got {value:?}"))),
        }
    }
}
/// Реализует извлечение аргумента для типа с плавающей точкой.
macro_rules! decimal {
    ($($ty:ty),*) => {$(impl FromArgument for $ty {
        fn from_argument(value: &str) -> Result<Self> {
            decimal_text(value.trim()).parse()
                .map_err(|_| Error::Argument(format!("expected {}, got {value:?}", stringify!($ty))))
        }
    })*};
}
/// Готовит строку для разбора числа с плавающей точкой.
///
/// # Параметры
///
/// - `value` — отдельный токен командной строки.
///
/// # Возвращаемое значение
///
/// Текст, подготовленный для разбора числа. Если преобразование не понадобилось, возвращается
/// заимствованная строка.
fn decimal_text(value: &str) -> std::borrow::Cow<'_, str> {
    if value.contains(',') {
        std::borrow::Cow::Owned(value.replace(',', "."))
    } else {
        std::borrow::Cow::Borrowed(value)
    }
}
decimal!(f32, f64);
#[cfg(feature = "numbers")]
pub use {bigdecimal::BigDecimal, num_bigint::BigInt};
#[cfg(feature = "numbers")]
impl FromArgument for BigInt {
    fn from_argument(value: &str) -> Result<Self> {
        let digits = value
            .strip_prefix('+')
            .or_else(|| value.strip_prefix('-'))
            .unwrap_or(value);
        if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
            return Err(Error::Argument(format!("expected BigInt, got {value:?}")));
        }
        value
            .parse()
            .map_err(|_| Error::Argument(format!("expected BigInt, got {value:?}")))
    }
}
#[cfg(feature = "numbers")]
impl FromArgument for BigDecimal {
    fn from_argument(value: &str) -> Result<Self> {
        if value.contains('_') || value.chars().any(char::is_whitespace) {
            return Err(Error::Argument(format!(
                "expected BigDecimal, got {value:?}"
            )));
        }
        decimal_text(value)
            .parse()
            .map_err(|_| Error::Argument(format!("expected BigDecimal, got {value:?}")))
    }
}
impl FromArgument for Duration {
    fn from_optional_argument(value: &str) -> Result<Option<Self>> {
        if value.trim().is_empty()
            || matches!(
                value.to_lowercase().as_str(),
                "inf" | "infinity" | "permanent" | "perm" | "forever" | "бессрочно" | "навсегда"
            )
        {
            Ok(None)
        } else {
            Self::from_argument(value).map(Some)
        }
    }
    fn from_argument(value: &str) -> Result<Self> {
        let mut rest = value.trim();
        let mut total = 0u64;
        if rest.is_empty() {
            return Err(Error::Argument("empty duration".into()));
        }
        while !rest.is_empty() {
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            let amount: u64 = rest[..end]
                .parse()
                .map_err(|_| Error::Argument("invalid duration amount".into()))?;
            rest = &rest[end..];
            let multiplier = if rest.is_empty() {
                1
            } else {
                let unit = rest.chars().next().unwrap();
                rest = &rest[unit.len_utf8()..];
                match unit {
                    'y' => 365 * 86400,
                    'M' => 30 * 86400,
                    'w' => 7 * 86400,
                    'd' => 86400,
                    'h' => 3600,
                    'm' => 60,
                    's' => 1,
                    _ => {
                        return Err(Error::Argument(
                            "unknown duration unit; use y, M, w, d, h, m, s".into(),
                        ))
                    }
                }
            };
            total = amount
                .checked_mul(multiplier)
                .and_then(|n| total.checked_add(n))
                .ok_or_else(|| Error::Argument("duration overflow".into()))?;
            rest = rest.trim_start();
        }
        if total == 0 {
            return Err(Error::Argument("duration must be positive".into()));
        }
        Ok(Duration::from_secs(total))
    }
}

/// Потребляет командные флаги и позиционные аргументы из уже токенизированного ввода.
pub struct Arguments {
    /// Аргументы, которые ещё предстоит обработать.
    values: Vec<String>,
    /// Показывает, что именованные параметры больше не распознаются.
    positional_only: bool,
}
impl Arguments {
    /// Начинает разбор токенов в их первоначальном порядке.
    ///
    /// # Параметры
    ///
    /// - `values` — токены команды в порядке их появления.
    ///
    /// # Возвращаемое значение
    ///
    /// Последовательный разборщик переданных токенов.
    pub fn new(values: Vec<String>) -> Self {
        Self {
            values,
            positional_only: false,
        }
    }
    /// Удаляет один длинный или короткий флаг перед разделителем `--`. Дублированный флаг возвращает
    /// ошибку и оставляет токены нетронутыми.
    ///
    /// # Параметры
    ///
    /// - `name` — длинное имя флага.
    /// - `short` — короткое имя того же флага.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true`, если флаг найден и удалён. Повторное указание флага даёт ошибку.
    pub fn flag(&mut self, name: &str, short: Option<char>) -> Result<bool> {
        if self.positional_only {
            return Ok(false);
        }
        let long = format!("--{name}");
        let short = short.map(|c| format!("-{c}"));
        let mut matches = self
            .values
            .iter()
            .take_while(|value| value.as_str() != "--")
            .enumerate()
            .filter_map(|(index, value)| {
                (value == &long || Some(value) == short.as_ref()).then_some(index)
            });
        let Some(index) = matches.next() else {
            return Ok(false);
        };
        if matches.next().is_some() {
            return Err(Error::Argument(format!("duplicate flag --{name}")));
        }
        self.values.remove(index);
        Ok(true)
    }
    /// Потребляет позиционный токен или возвращает ошибку, называя недостающий параметр.
    ///
    /// # Параметры
    ///
    /// - `name` — название позиционного аргумента для сообщения об ошибке.
    ///
    /// # Возвращаемое значение
    ///
    /// Разобранное значение аргумента в запрошенном типе.
    pub fn required<T: FromArgument>(&mut self, name: &str) -> Result<T> {
        self.optional()?
            .ok_or_else(|| Error::Argument(format!("missing {name}")))
    }
    /// Пропускает разделитель -- и включает разбор оставшихся аргументов как позиционных.
    fn consume_separator(&mut self) {
        if !self.positional_only && self.values.first().map(String::as_str) == Some("--") {
            self.values.remove(0);
            self.positional_only = true;
        }
    }
    /// Потребляет следующий позиционный токен, если он присутствует.
    ///
    /// # Возвращаемое значение
    ///
    /// Разобранное значение следующего токена или `None`, если позиционных токенов больше нет.
    pub fn optional<T: FromArgument>(&mut self) -> Result<Option<T>> {
        self.consume_separator();
        if self.values.is_empty() {
            return Ok(None);
        }
        T::from_optional_argument(&self.values.remove(0))
    }
    /// Потребляет все оставшиеся позиционные токены по порядку.
    ///
    /// # Возвращаемое значение
    ///
    /// Разобранные позиционные аргументы в исходном порядке.
    pub fn rest<T: FromArgument>(&mut self) -> Result<Vec<T>> {
        self.consume_separator();
        std::mem::take(&mut self.values)
            .into_iter()
            .map(|value| T::from_argument(&value))
            .collect()
    }
    /// Успешно, если парсинг потребляет все аргументы, принимается окончательный разделитель.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если после разбора не осталось неожиданных аргументов.
    pub fn finish(mut self) -> Result<()> {
        self.consume_separator();
        if self.values.is_empty() {
            Ok(())
        } else {
            Err(Error::Argument(format!(
                "unexpected arguments: {}",
                self.values.join(" ")
            )))
        }
    }
}
