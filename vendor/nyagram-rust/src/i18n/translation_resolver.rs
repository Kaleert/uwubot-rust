use crate::{Error, Result};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone)]
/// Фрагмент разобранного шаблона перевода.
enum Segment {
    /// Литеральный текст шаблона.
    Text(String),
    /// Ссылка на именованный параметр.
    Parameter(String),
}
#[derive(Clone)]
/// Разобранный шаблон фразы и набор используемых параметров.
pub(crate) struct Template {
    /// Части шаблона в порядке подстановки.
    parts: Arc<Vec<Segment>>,
}
impl Template {
    /// Разбивает текст на литеральные фрагменты и подставляемые параметры.
    ///
    /// # Параметры
    ///
    /// - `text` — исходный шаблон фразы с именованными параметрами.
    ///
    /// # Возвращаемое значение
    ///
    /// Скомпилированный шаблон с текстовыми частями и параметрами.
    pub(crate) fn parse(text: &str) -> Result<Self> {
        let mut input = text.chars().peekable();
        let mut parts = Vec::new();
        let mut literal = String::new();
        while let Some(c) = input.next() {
            match c {
                '{' if input.peek() == Some(&'{') => {
                    input.next();
                    literal.push('{');
                }
                '}' if input.peek() == Some(&'}') => {
                    input.next();
                    literal.push('}');
                }
                '{' => {
                    if !literal.is_empty() {
                        parts.push(Segment::Text(std::mem::take(&mut literal)));
                    }
                    let mut name = String::new();
                    let mut closed = false;
                    for c in input.by_ref() {
                        if c == '}' {
                            closed = true;
                            break;
                        }
                        name.push(c);
                    }
                    if !closed
                        || name.is_empty()
                        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        return Err(Error::Translation(
                            "invalid placeholder; use {name}, {{ and }}".into(),
                        ));
                    }
                    parts.push(Segment::Parameter(name));
                }
                '}' => return Err(Error::Translation("unmatched closing brace".into())),
                c => literal.push(c),
            }
        }
        if !literal.is_empty() {
            parts.push(Segment::Text(literal));
        }
        Ok(Self {
            parts: Arc::new(parts),
        })
    }
    /// Имена параметров, найденные в шаблоне.
    ///
    /// # Возвращаемое значение
    ///
    /// Набор уникальных имён параметров шаблона.
    pub(crate) fn parameters(&self) -> HashSet<&str> {
        self.parts
            .iter()
            .filter_map(|part| {
                if let Segment::Parameter(name) = part {
                    Some(name.as_str())
                } else {
                    None
                }
            })
            .collect()
    }
}

/// Названные замены вставляются буквально, без рекурсивной оценки или побега.
pub struct TranslationResolver {
    /// Возвращает готовый шаблон из кэша или разбирает и сохраняет его.
    template: Template,
    /// Возвращает набор имён параметров в шаблоне.
    parameters: HashMap<String, String>,
}
impl TranslationResolver {
    /// Создаёт обработчик с пустым кэшем шаблонов.
    ///
    /// # Параметры
    ///
    /// - `template` — скомпилированный шаблон для подстановки параметров.
    ///
    /// # Возвращаемое значение
    ///
    /// Объект перевода с пустым набором значений для подстановки.
    pub(crate) fn new(template: Template) -> Self {
        Self {
            template,
            parameters: HashMap::new(),
        }
    }
    /// Устанавливает или заменяет именованную замену.
    ///
    /// # Параметры
    ///
    /// - `name` — имя параметра в шаблоне.
    /// - `value` — значение для подстановки.
    ///
    /// # Возвращаемое значение
    ///
    /// Объект перевода с сохранённым значением параметра.
    pub fn param(mut self, name: impl Into<String>, value: impl ToString) -> Self {
        self.parameters.insert(name.into(), value.to_string());
        self
    }
    /// Осуществляет перевод, возвращая ошибку, если именованная замена отсутствует.
    ///
    /// # Возвращаемое значение
    ///
    /// Переведённая строка с подставленными значениями параметров.
    pub fn render(self) -> Result<String> {
        let mut output = String::new();
        for part in self.template.parts.iter() {
            match part {
                Segment::Text(text) => output.push_str(text),
                Segment::Parameter(name) => output.push_str(
                    self.parameters
                        .get(name)
                        .ok_or_else(|| Error::Translation(format!("missing placeholder {name}")))?,
                ),
            }
        }
        Ok(output)
    }
}
