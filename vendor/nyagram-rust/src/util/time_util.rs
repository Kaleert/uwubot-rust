use crate::{i18n::LocaleService, Result};
use std::time::Duration;
/// Выберите русский стиль `one`, `few` или `many` ключ перевода.
///
/// # Параметры
///
/// - `number` — число, для которого выбирается форма русского слова.
///
/// # Возвращаемое значение
///
/// Ключ русской формы множественного числа для заданного числа.
pub fn plural_form(number: u64) -> &'static str {
    if (11..=19).contains(&(number % 100)) {
        "many"
    } else {
        match number % 10 {
            1 => "one",
            2..=4 => "few",
            _ => "many",
        }
    }
}
/// Формирует целые секунды как локализованные единицы. Отсутствующая продолжительность использует ярлык
/// бесконечности.
///
/// # Параметры
///
/// - `duration` — продолжительность или `None` для обозначения бесконечности.
/// - `service` — сервис локализации единиц времени.
/// - `locale` — код локали, для которой выполняется операция.
///
/// # Возвращаемое значение
///
/// Локализованное представление продолжительности.
pub fn format_duration(
    duration: Option<Duration>,
    service: &LocaleService,
    locale: &str,
) -> Result<String> {
    let Some(duration) = duration else {
        return service.translate(locale, "time.infinity")?.render();
    };
    let mut seconds = duration.as_secs();
    if seconds == 0 {
        return service.translate(locale, "time.zero")?.render();
    }
    let mut parts = Vec::new();
    for (unit, size) in [
        ("years", 365 * 86400),
        ("months", 30 * 86400),
        ("weeks", 7 * 86400),
        ("days", 86400),
        ("hours", 3600),
        ("minutes", 60),
        ("seconds", 1),
    ] {
        let amount = seconds / size;
        seconds %= size;
        if amount > 0 {
            parts.push(format!(
                "{}{}",
                amount,
                service
                    .translate(locale, &format!("time.{unit}.{}", plural_form(amount)))?
                    .render()?
            ));
        }
    }
    Ok(parts.join(" "))
}
