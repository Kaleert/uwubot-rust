use super::{
    translation_resolver::Template, LocaleResolver, TelegramLocaleResolver, TranslationResolver,
};
use crate::{Context, Error, Result};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

/// Встроенные фразы фреймворка.
const BUILTINS: &[(&str, &[(&str, &str)])] = &[
    (
        "ru",
        &[
            (
                "error.arguments",
                "Неверные аргументы.\nИспользование: {usage}",
            ),
            (
                "error.callback",
                "Некорректные данные кнопки. Откройте меню заново.",
            ),
            ("error.denied", "Недостаточно прав для этого действия."),
            (
                "error.rate_limit",
                "Слишком часто. Повторите через {seconds} сек.",
            ),
            ("help.title", "Доступные команды:"),
        ],
    ),
    (
        "en",
        &[
            ("error.arguments", "Invalid arguments.\nUsage: {usage}"),
            (
                "error.callback",
                "Invalid button data. Please open the menu again.",
            ),
            (
                "error.denied",
                "You do not have permission to perform this action.",
            ),
            (
                "error.rate_limit",
                "Too many requests. Try again in {seconds} seconds.",
            ),
            ("help.title", "Available commands:"),
        ],
    ),
];
/// Каталоги переводов и разрешение локализации для приложения бота.
#[derive(Clone)]
pub struct LocaleService {
    /// Локаль по умолчанию, используемая при поиске перевода.
    default_locale: String,
    /// Загруженные переводы по локалям и ключам.
    catalogs: BTreeMap<String, BTreeMap<String, Template>>,
    /// Кэш разбора шаблонов для подстановки параметров.
    resolver: Arc<dyn LocaleResolver>,
}
impl Default for LocaleService {
    fn default() -> Self {
        Self::new("ru").expect("built-in locale and templates are valid")
    }
}
impl LocaleService {
    /// Включает в себя русскую и английскую фреймворк-струны; локальное сопоставление нечувствительно к
    /// случаю.
    ///
    /// # Параметры
    ///
    /// - `default_locale` — код локали, используемой по умолчанию.
    ///
    /// # Возвращаемое значение
    ///
    /// Сервис локализации с локалью по умолчанию и встроенным каталогом фраз.
    pub fn new(default_locale: &str) -> Result<Self> {
        let mut service = Self {
            default_locale: normalize(default_locale)?,
            catalogs: BTreeMap::new(),
            resolver: Arc::new(TelegramLocaleResolver),
        };
        for (locale, entries) in BUILTINS {
            service = service.catalog(
                locale,
                entries
                    .iter()
                    .map(|(key, value)| ((*key).to_owned(), (*value).to_owned())),
            )?;
        }
        for (locale, units, infinity, zero) in [
            (
                "ru",
                ["г.", "мес.", "нед.", "д.", "ч.", "мин.", "сек."],
                "бессрочно",
                "0 сек.",
            ),
            ("en", ["y", "mo", "w", "d", "h", "m", "s"], "forever", "0s"),
        ] {
            let mut entries = vec![
                ("time.infinity".into(), infinity.into()),
                ("time.zero".into(), zero.into()),
            ];
            for (unit, label) in [
                "years", "months", "weeks", "days", "hours", "minutes", "seconds",
            ]
            .iter()
            .zip(units)
            {
                for form in ["one", "few", "many"] {
                    entries.push((format!("time.{unit}.{form}"), label.into()));
                }
            }
            service = service.catalog(locale, entries)?;
        }
        Ok(service)
    }
    /// Заменяет решатель, используемый для выбора языка для обновления.
    ///
    /// # Параметры
    ///
    /// - `resolver` — стратегия выбора локали по контексту обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Сервис локализации с выбранной стратегией определения локали.
    pub fn resolver(mut self, resolver: impl LocaleResolver) -> Self {
        self.resolver = Arc::new(resolver);
        self
    }
    /// Возвращает отсылку к нормализованной резервной локализации.
    ///
    /// # Возвращаемое значение
    ///
    /// Код локали по умолчанию.
    pub fn default_locale(&self) -> &str {
        &self.default_locale
    }
    /// Возвращает выбранную локацию, возвращаясь к по умолчанию для отсутствующего или недействительного
    /// тега.
    ///
    /// # Параметры
    ///
    /// - `ctx` — контекст текущего обновления Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Код локали, выбранной для текущего обновления.
    pub fn resolve(&self, ctx: &Context) -> String {
        self.resolver
            .resolve(ctx)
            .and_then(|locale| normalize(&locale).ok())
            .unwrap_or_else(|| self.default_locale.clone())
    }
    /// Объединение плоского каталога. Ранее построенные/клонированные сервисы не изменяются.
    ///
    /// # Параметры
    ///
    /// - `locale` — код локали, для которой выполняется операция.
    /// - `entries` — записи каталога переводов.
    ///
    /// # Возвращаемое значение
    ///
    /// Сервис локализации с добавленными переводами.
    pub fn catalog(
        mut self,
        locale: &str,
        entries: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self> {
        let locale = normalize(locale)?;
        let mut compiled = BTreeMap::new();
        for (key, text) in entries {
            if key.is_empty() {
                return Err(Error::Translation("translation key cannot be empty".into()));
            }
            let template = Template::parse(&text)?;
            if let Some((_, builtin)) = BUILTINS[0].1.iter().find(|(name, _)| *name == key) {
                let expected = Template::parse(builtin)?;
                if !template.parameters().is_subset(&expected.parameters()) {
                    return Err(Error::Translation(format!(
                        "unsupported placeholder in framework key {key}"
                    )));
                }
            }
            if compiled.insert(key.clone(), template).is_some() {
                return Err(Error::Translation(format!(
                    "duplicate translation key {key}"
                )));
            }
        }
        self.catalogs.entry(locale).or_default().extend(compiled);
        Ok(self)
    }
    /// Загружает объект JSON. Имена вложенных ключей объединяются через точку. Значения должны быть
    /// строками.
    ///
    /// # Параметры
    ///
    /// - `locale` — код локали, для которой выполняется операция.
    /// - `input` — исходный JSON каталога переводов.
    ///
    /// # Возвращаемое значение
    ///
    /// Сервис локализации с добавленными переводами.
    pub fn with_json(self, locale: &str, input: &str) -> Result<Self> {
        let input: serde_json::Value =
            serde_json::from_str(input).map_err(|e| Error::Translation(e.to_string()))?;
        let mut entries = BTreeMap::new();
        flatten("", &input, &mut entries)?;
        self.catalog(locale, entries)
    }
    /// Выискивает ключ через запрашиваемую локализацию и ее родителей, а затем цепочку локализации по
    /// умолчанию.
    ///
    /// # Параметры
    ///
    /// - `locale` — код локали, для которой выполняется операция.
    /// - `key` — ключ фразы в каталоге переводов.
    ///
    /// # Возвращаемое значение
    ///
    /// Объект перевода, в который можно подставить параметры фразы.
    pub fn translate(&self, locale: &str, key: &str) -> Result<TranslationResolver> {
        let locale = normalize(locale)?;
        let mut seen = HashSet::new();
        for candidate in chain(&locale)
            .into_iter()
            .chain(chain(&self.default_locale))
        {
            if !seen.insert(candidate.clone()) {
                continue;
            }
            if let Some(template) = self
                .catalogs
                .get(&candidate)
                .and_then(|catalog| catalog.get(key))
            {
                return Ok(TranslationResolver::new(template.clone()));
            }
        }
        Err(Error::Translation(format!(
            "missing translation {key} for {locale}"
        )))
    }
    /// Проверяет параметры шаблонов для одинаковых ключей в разных локалях.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
    /// возвращается как ошибка.
    pub(crate) fn validate(&self) -> Result<()> {
        for (key, _) in BUILTINS[0].1 {
            self.translate(&self.default_locale, key)?;
        }
        Ok(())
    }
}
/// Приводит идентификатор локали к форме, используемой при поиске.
///
/// # Параметры
///
/// - `locale` — код локали, для которой выполняется операция.
///
/// # Возвращаемое значение
///
/// Нормализованный код локали.
fn normalize(locale: &str) -> Result<String> {
    let value = locale.replace('_', "-").to_ascii_lowercase();
    let mut parts = value.split('-');
    let primary = parts.next().unwrap_or("");
    if !(2..=8).contains(&primary.len())
        || !primary.chars().all(|c| c.is_ascii_alphabetic())
        || !parts
            .all(|p| (1..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        return Err(Error::Translation(
            "invalid locale; use a language tag such as en, en-US or zh-Hant-TW".into(),
        ));
    }
    Ok(value)
}
/// Строит порядок поиска перевода для запрошенной и резервной локалей.
///
/// # Параметры
///
/// - `locale` — код локали, для которой выполняется операция.
///
/// # Возвращаемое значение
///
/// Локали в порядке поиска, от конкретной до более общей.
fn chain(locale: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = locale;
    loop {
        result.push(current.to_owned());
        match current.rsplit_once('-') {
            Some((parent, _)) => current = parent,
            None => break,
        }
    }
    result
}
/// Разворачивает вложенный JSON переводов в плоские ключи.
///
/// # Параметры
///
/// - `prefix` — иерархический префикс ключа.
/// - `value` — текущий узел JSON.
/// - `entries` — таблица для записи развёрнутых переводов.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())` после записи переводов из вложенной структуры. Некорректный узел даёт ошибку.
fn flatten(
    prefix: &str,
    value: &serde_json::Value,
    entries: &mut BTreeMap<String, String>,
) -> Result<()> {
    match value {
        serde_json::Value::Object(map) => {
            for (key, value) in map {
                if key.is_empty() {
                    return Err(Error::Translation("translation key cannot be empty".into()));
                }
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(&path, value, entries)?;
            }
            Ok(())
        }
        serde_json::Value::String(text) if !prefix.is_empty() => {
            if entries.insert(prefix.into(), text.clone()).is_some() {
                return Err(Error::Translation(format!("colliding dotted key {prefix}")));
            }
            Ok(())
        }
        _ => Err(Error::Translation(
            "catalog must be an object containing strings or nested objects".into(),
        )),
    }
}
