use crate::*;
use std::sync::Arc;
/// `*`/`?` соответствует одному сегменту; `**` охватывает сегменты. Как пространства, так
/// и разрезает разграничивающие командные сегменты.
pub struct RoutedMiddleware {
    /// Шаблоны маршрутов, к которым применяется обработчик.
    patterns: Vec<Vec<String>>,
    /// Промежуточный обработчик, вызываемый при совпадении маршрута.
    inner: Arc<dyn Middleware>,
}
impl RoutedMiddleware {
    /// Обертывает промежуточное ПО для сопоставления командных путей. Пустой список соответствует всем
    /// командам.
    ///
    /// # Параметры
    ///
    /// - `patterns` — шаблоны путей, на которых применяется middleware.
    /// - `inner` — промежуточный обработчик для совпавших путей.
    ///
    /// # Возвращаемое значение
    ///
    /// Промежуточный обработчик с проверенными шаблонами маршрутов.
    pub fn new(
        patterns: impl IntoIterator<Item = impl Into<String>>,
        inner: impl Middleware,
    ) -> Result<Self> {
        let patterns = patterns
            .into_iter()
            .map(Into::into)
            .map(|p: String| {
                if p.is_empty() || p.len() > 256 {
                    Err(Error::Configuration(
                        "invalid middleware route pattern".into(),
                    ))
                } else {
                    Ok(p.split([' ', '/'])
                        .filter(|p| !p.is_empty())
                        .map(str::to_owned)
                        .collect())
                }
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            patterns,
            inner: Arc::new(inner),
        })
    }
    /// Проверяет маршрут по настроенным шаблонам.
    ///
    /// # Параметры
    ///
    /// - `path` — полный путь маршрута обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true`, если маршрут совпал хотя бы с одним шаблоном или список шаблонов пуст.
    fn matches(&self, path: &str) -> bool {
        let parts: Vec<_> = path.split([' ', '/']).filter(|p| !p.is_empty()).collect();
        self.patterns.is_empty()
            || self
                .patterns
                .iter()
                .any(|pattern| path_matches(pattern, &parts))
    }
}
impl Middleware for RoutedMiddleware {
    fn handle(&self, ctx: Context, next: Next) -> BoxFuture<Result<()>> {
        if ctx
            .command_meta()
            .is_some_and(|meta| self.matches(&meta.path))
        {
            self.inner.handle(ctx, next)
        } else {
            next.run(ctx)
        }
    }
}
/// Сопоставляет маршрут с шаблоном, разбивая их на сегменты.
///
/// # Параметры
///
/// - `pattern` — шаблон пути с разделёнными сегментами.
/// - `parts` — сегменты проверяемого пути.
///
/// # Возвращаемое значение
///
/// Значение `true`, если шаблон покрывает все сегменты пути.
fn path_matches(pattern: &[String], parts: &[&str]) -> bool {
    let mut previous = vec![false; parts.len() + 1];
    previous[0] = true;
    for segment in pattern {
        let mut next = vec![false; parts.len() + 1];
        if segment == "**" {
            next[0] = previous[0];
            for i in 1..=parts.len() {
                next[i] = previous[i] || next[i - 1];
            }
        } else {
            for i in 1..=parts.len() {
                next[i] = previous[i - 1] && segment_matches(segment, parts[i - 1]);
            }
        }
        previous = next;
    }
    previous[parts.len()]
}
/// Проверяет совпадение сегмента маршрута с шаблоном.
///
/// # Параметры
///
/// - `pattern` — шаблон одного сегмента пути.
/// - `value` — сегмент проверяемого пути.
///
/// # Возвращаемое значение
///
/// Значение `true`, если шаблон со звёздочками покрывает весь сегмент.
fn segment_matches(pattern: &str, value: &str) -> bool {
    let value: Vec<_> = value.chars().collect();
    let mut previous = vec![false; value.len() + 1];
    previous[0] = true;
    for c in pattern.chars() {
        let mut next = vec![false; value.len() + 1];
        if c == '*' {
            next[0] = previous[0];
            for i in 1..=value.len() {
                next[i] = previous[i] || next[i - 1];
            }
        } else {
            for i in 1..=value.len() {
                next[i] = previous[i - 1] && (c == '?' || c == value[i - 1]);
            }
        }
        previous = next;
    }
    previous[value.len()]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ant_patterns_respect_segments_and_unicode() {
        for (pattern, path, expected) in [
            ("/admin/**", "/admin ban user", true),
            ("/admin/*", "/admin ban user", false),
            ("/admin/?ан", "/admin бан", true),
            ("/admin/**", "/administrator", false),
        ] {
            let middleware = RoutedMiddleware::new([pattern], LoggingMiddleware).unwrap();
            assert_eq!(middleware.matches(path), expected);
        }
    }
}
