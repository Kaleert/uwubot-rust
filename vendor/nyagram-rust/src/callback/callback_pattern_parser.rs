use crate::*;
use std::collections::{HashMap, HashSet, VecDeque};
#[derive(Clone, Debug)]
/// Часть скомпилированного шаблона callback_data.
enum Token {
    /// Фрагмент, который должен совпасть с данными как есть.
    Literal(char),
    /// Место, из которого извлекается значение именованной переменной.
    Variable(usize),
}
/// Проверяет, допустим ли символ в имени переменной шаблона.
///
/// # Параметры
///
/// - `c` — проверяемый символ имени переменной.
///
/// # Возвращаемое значение
///
/// Значение `true`, если символ допустим внутри захвата. Переводы строк исключены.
// Java Pattern's dot without DOTALL excludes these five line terminators.
fn variable_char(c: char) -> bool {
    !matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}
/// Составленный шаблон обратного вызова. Переменные захватывают непустые строки UTF-8, включая
/// разграничители. Матчирование использует ограниченное динамическое программирование, без регекса VM.
#[derive(Clone, Debug)]
pub struct CompiledCallbackPattern {
    /// Исходный текст шаблона callback_data.
    source: String,
    /// Литералы и переменные в порядке сопоставления.
    tokens: Vec<Token>,
    /// Имена переменных в порядке их появления в шаблоне.
    names: Vec<String>,
}
impl CompiledCallbackPattern {
    /// Составляет шаблон и проверяет переменные имена и минимальную длину полезной нагрузки.
    ///
    /// # Параметры
    ///
    /// - `pattern` — шаблон данных callback с именованными захватами.
    ///
    /// # Возвращаемое значение
    ///
    /// Скомпилированный шаблон для повторного сопоставления данных callback.
    pub fn compile(pattern: &str) -> Result<Self> {
        if pattern.is_empty() {
            return Err(Error::Registration("empty callback pattern".into()));
        }
        let mut chars = pattern.chars();
        let mut tokens = Vec::new();
        let mut names = Vec::new();
        let mut seen = HashSet::new();
        let mut minimum = 0;
        while let Some(c) = chars.next() {
            match c {
                '{' => {
                    let mut name = String::new();
                    let mut closed = false;
                    for c in chars.by_ref() {
                        if c == '}' {
                            closed = true;
                            break;
                        }
                        if !c.is_ascii_alphanumeric() && c != '_' {
                            return Err(Error::Registration("invalid callback variable".into()));
                        }
                        name.push(c);
                        if name.len() > 64 {
                            return Err(Error::Registration(
                                "callback variable name too long".into(),
                            ));
                        }
                    }
                    if !closed || name.is_empty() || !seen.insert(name.clone()) {
                        return Err(Error::Registration(
                            "invalid or duplicate callback variable".into(),
                        ));
                    }
                    tokens.push(Token::Variable(names.len()));
                    names.push(name);
                    minimum += 1;
                }
                '}' => return Err(Error::Registration("unmatched callback brace".into())),
                c => {
                    tokens.push(Token::Literal(c));
                    minimum += c.len_utf8();
                }
            }
            if minimum > 64 {
                return Err(Error::Registration(
                    "callback template cannot fit in 64 bytes".into(),
                ));
            }
        }
        Ok(Self {
            source: pattern.into(),
            tokens,
            names,
        })
    }
    /// Возвращает ссылку на оригинальный текст шаблона.
    ///
    /// # Возвращаемое значение
    ///
    /// Исходный текст шаблона callback.
    pub fn source(&self) -> &str {
        &self.source
    }
    /// Проверьте, соответствует ли полная полезная нагрузка обратного вызова шаблону.
    ///
    /// # Параметры
    ///
    /// - `data` — полная строка данных callback-запроса Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true`, если шаблон покрывает всю строку данных callback.
    pub fn is_match(&self, data: &str) -> bool {
        if self.names.is_empty() {
            return data == self.source;
        }
        self.match_positions(data).is_some()
    }
    /// Сопоставляет данные с шаблоном и определяет позиции захваченных переменных.
    ///
    /// # Параметры
    ///
    /// - `data` — полная строка данных callback-запроса Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Символы входной строки и таблица совпадений или `None`, если сопоставление невозможно.
    fn match_positions(&self, data: &str) -> Option<(Vec<char>, Vec<bool>)> {
        if data.is_empty() || data.len() > 64 {
            return None;
        }
        let chars: Vec<_> = data.chars().collect();
        let n = chars.len();
        let width = n + 1;
        let mut table = vec![false; (self.tokens.len() + 1) * width];
        table[self.tokens.len() * width + n] = true;
        for i in (0..self.tokens.len()).rev() {
            for j in (0..n).rev() {
                table[i * width + j] = match self.tokens[i] {
                    Token::Literal(c) => c == chars[j] && table[(i + 1) * width + j + 1],
                    Token::Variable(_) => {
                        variable_char(chars[j])
                            && (table[(i + 1) * width + j + 1] || table[i * width + j + 1])
                    }
                };
            }
        }
        if table[0] {
            Some((chars, table))
        } else {
            None
        }
    }
    /// Возвращает захваченные переменные для совпадения. Ранние переменные берут самый короткий
    /// жизнеспособный захват.
    ///
    /// # Параметры
    ///
    /// - `data` — полная строка данных callback-запроса Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Таблица имён и значений захватов или `None`, если данные не совпали с шаблоном.
    pub fn variables(&self, data: &str) -> Option<HashMap<String, String>> {
        if self.names.is_empty() {
            return self.is_match(data).then(HashMap::new);
        }
        let (chars, table) = self.match_positions(data)?;
        let width = chars.len() + 1;
        let mut positions: Vec<_> = data.char_indices().map(|(i, _)| i).collect();
        positions.push(data.len());
        let mut at = 0;
        let mut result = HashMap::with_capacity(self.names.len());
        for (i, token) in self.tokens.iter().enumerate() {
            match token {
                Token::Literal(_) => at += 1,
                Token::Variable(name) => {
                    let end = (at + 1..width).find(|end| table[(i + 1) * width + end])?;
                    result.insert(
                        self.names[*name].clone(),
                        data[positions[at]..positions[end]].into(),
                    );
                    at = end;
                }
            }
        }
        Some(result)
    }
}
/// Проверьте, может ли быть зарегистрирован шаблон обратного вызова.
///
/// # Параметры
///
/// - `pattern` — шаблон данных callback с именованными захватами.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub fn validate_pattern(pattern: &str) -> Result<()> {
    CompiledCallbackPattern::compile(pattern).map(|_| ())
}
/// Сопоставляет части шаблона с данными callback и заполняет захваты.
///
/// # Параметры
///
/// - `pattern` — шаблон данных callback с именованными захватами.
/// - `data` — полная строка данных callback-запроса Telegram.
///
/// # Возвращаемое значение
///
/// Таблица имён и значений захватов или `None`, если данные не совпали с шаблоном.
pub(crate) fn match_callback(
    pattern: &CompiledCallbackPattern,
    data: &str,
) -> Option<HashMap<String, String>> {
    pattern.variables(data)
}
/// Пересечение двух небольших NFA, ограниченных 64-байтовым пределом полезной нагрузки Telegram.
///
/// # Параметры
///
/// - `a` — первый скомпилированный шаблон.
/// - `b` — второй скомпилированный шаблон.
///
/// # Возвращаемое значение
///
/// Значение `true`, если существует строка длиной не более 64 байтов, подходящая под оба шаблона.
pub(crate) fn patterns_overlap(a: &CompiledCallbackPattern, b: &CompiledCallbackPattern) -> bool {
    let width = b.tokens.len() + 1;
    let mut distance = vec![usize::MAX; (a.tokens.len() + 1) * width];
    distance[0] = 0;
    let mut queue = VecDeque::from([(0, 0)]);
    while let Some((i, j)) = queue.pop_front() {
        let cost = distance[i * width + j];
        if i == a.tokens.len() && j == b.tokens.len() {
            return true;
        }
        let (Some(left), Some(right)) = (a.tokens.get(i), b.tokens.get(j)) else {
            continue;
        };
        let size = match (left, right) {
            (Token::Literal(a), Token::Literal(b)) if a != b => continue,
            (Token::Literal(c), Token::Variable(_)) | (Token::Variable(_), Token::Literal(c))
                if !variable_char(*c) =>
            {
                continue
            }
            (Token::Literal(c), _) | (_, Token::Literal(c)) => c.len_utf8(),
            _ => 1,
        };
        let cost = cost + size;
        if cost > 64 {
            continue;
        }
        let next_a = if matches!(left, Token::Variable(_)) {
            vec![i, i + 1]
        } else {
            vec![i + 1]
        };
        let next_b = if matches!(right, Token::Variable(_)) {
            vec![j, j + 1]
        } else {
            vec![j + 1]
        };
        for x in next_a {
            for y in &next_b {
                let slot = x * width + y;
                if cost < distance[slot] {
                    distance[slot] = cost;
                    queue.push_back((x, *y));
                }
            }
        }
    }
    false
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_variables_match_unicode_and_colons() {
        let p = CompiledCallbackPattern::compile("open_{id}/{name}").unwrap();
        let vars = p.variables("open_42/имя:фамилия").unwrap();
        assert_eq!(vars["id"], "42");
        assert_eq!(vars["name"], "имя:фамилия");
        assert!(!p.is_match("open_/x"));
    }
    #[test]
    fn line_breaks_do_not_create_false_callback_intersections() {
        let variable = CompiledCallbackPattern::compile("x:{id}").unwrap();
        let literal = CompiledCallbackPattern::compile("x:\n").unwrap();
        assert!(!patterns_overlap(&variable, &literal));
        assert!(patterns_overlap(&literal, &literal));
        assert!(literal.is_match("x:\n"));
        assert!(!variable.is_match("x:\n"));
    }
    #[test]
    fn intersection_checks_literals_and_nonempty_captures() {
        for (a, b, yes) in [
            ("a:{id}", "a:42", true),
            ("a{id}z", "a{x}y", false),
            ("{a}{b}", "x", false),
            ("{a}{b}", "xy", true),
            ("a{x}z", "a2{y}", true),
        ] {
            assert_eq!(
                patterns_overlap(
                    &CompiledCallbackPattern::compile(a).unwrap(),
                    &CompiledCallbackPattern::compile(b).unwrap()
                ),
                yes,
                "{a} {b}"
            );
        }
    }
}
