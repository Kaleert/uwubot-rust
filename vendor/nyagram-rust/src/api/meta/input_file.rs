use crate::api::{Error, Result};
use bytes::Bytes;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    fmt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};
/// Счётчик для уникальных имён частей multipart-запроса.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Ссылка на файл Telegram или загрузка из байтов или локальный путь.
///
/// Загрузки требуют функции `multipart` и используют тот же идентификатор вложения, когда значение
/// клонируется.
#[derive(Clone)]
pub struct InputFile {
    /// Источник файла: удалённая ссылка или локальные данные для загрузки.
    pub(crate) source: Source,
}
#[derive(Clone)]
/// Различает строковую ссылку и файл, прикрепляемый к запросу.
pub(crate) enum Source {
    /// Идентификатор Telegram или URL, который Telegram загрузит сам.
    Reference(String),
    /// Локальное вложение, отправляемое как часть multipart-запроса.
    Upload(Arc<Upload>),
}
/// Метаданные и содержимое локального вложения.
pub(crate) struct Upload {
    /// Имя части multipart-запроса для ссылки attach://.
    pub id: u64,
    /// Имя файла, передаваемое Telegram при загрузке.
    pub name: String,
    /// Байты вложения или путь к файлу.
    pub data: UploadData,
}
/// Способ получения содержимого локального вложения.
pub(crate) enum UploadData {
    /// Содержимое, уже загруженное в память.
    Bytes(Bytes),
    /// Локальный файл, который открывается при отправке запроса.
    Path(PathBuf),
}
impl InputFile {
    /// Ссылка на идентификатор файла Telegram или URL без загрузки локального файла.
    ///
    /// # Параметры
    ///
    /// - `value` — идентификатор файла Telegram или URL, доступный Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Файловая ссылка, которая передаётся Telegram без локальной загрузки.
    pub fn reference(value: impl Into<String>) -> Self {
        Self {
            source: Source::Reference(value.into()),
        }
    }
    /// Подготавливает загрузку из общего байт-буфера с именем файла.
    ///
    /// # Параметры
    ///
    /// - `name` — имя файла для multipart-запроса.
    /// - `data` — содержимое файла в памяти.
    ///
    /// # Возвращаемое значение
    ///
    /// Вложение multipart, использующее переданные байты и имя.
    pub fn bytes(name: impl Into<String>, data: impl Into<Bytes>) -> Result<Self> {
        Self::upload(name.into(), UploadData::Bytes(data.into()))
    }
    /// Подготавливает локальную загрузку файла. Файл открывается при отправке запроса.
    ///
    /// # Параметры
    ///
    /// - `path` — локальный путь к файлу с именем в UTF-8.
    ///
    /// # Возвращаемое значение
    ///
    /// Вложение multipart с именем файла из пути. Содержимое читается при отправке.
    pub fn path(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| Error::Configuration("file path needs a UTF-8 filename".into()))?;
        Self::upload(name.into(), UploadData::Path(path.to_owned()))
    }
    /// Создаёт вложение для multipart-запроса.
    ///
    /// # Параметры
    ///
    /// - `name` — имя файла для multipart-запроса.
    /// - `data` — содержимое файла или путь к нему.
    ///
    /// # Возвращаемое значение
    ///
    /// Вложение multipart с выделенным идентификатором. Некорректное имя или исчерпание
    /// идентификаторов дают ошибку.
    fn upload(name: String, data: UploadData) -> Result<Self> {
        if name.is_empty() || name.contains(['\r', '\n']) {
            return Err(Error::Configuration("invalid upload filename".into()));
        }
        let id = NEXT_ID
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| Error::Configuration("attachment ID overflow".into()))?;
        Ok(Self {
            source: Source::Upload(Arc::new(Upload { id, name, data })),
        })
    }
    /// Возвращает имя файла, используемое для многочастной загрузки.
    ///
    /// # Возвращаемое значение
    ///
    /// Имя multipart-вложения или `None` для ссылки на файл.
    pub fn file_name(&self) -> Option<&str> {
        match &self.source {
            Source::Upload(file) => Some(&file.name),
            _ => None,
        }
    }
    /// Возвращает размер загрузки в памяти в байтах.
    ///
    /// # Возвращаемое значение
    ///
    /// Размер вложения из буфера в байтах. Для файла по пути или ссылки возвращает `None`.
    pub fn byte_len(&self) -> Option<usize> {
        match &self.source {
            Source::Upload(file) => match &file.data {
                UploadData::Bytes(bytes) => Some(bytes.len()),
                _ => None,
            },
            _ => None,
        }
    }
    /// Возвращает локальный путь загрузки на основе пути.
    ///
    /// # Возвращаемое значение
    ///
    /// Путь к вложению на диске или `None` для остальных источников.
    pub fn source_path(&self) -> Option<&Path> {
        match &self.source {
            Source::Upload(file) => match &file.data {
                UploadData::Path(path) => Some(path),
                _ => None,
            },
            _ => None,
        }
    }
    /// Возвращает строковое представление файла для запроса Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Исходная строковая ссылка или ссылка `attach://` на локальное вложение в multipart-запросе.
    pub(crate) fn wire(&self) -> String {
        match &self.source {
            Source::Reference(s) => s.clone(),
            Source::Upload(file) => format!("attach://nyagram_{}", file.id),
        }
    }
}
impl fmt::Debug for InputFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.source {
            Source::Reference(s) => f.debug_tuple("Reference").field(s).finish(),
            Source::Upload(u) => f
                .debug_struct("Upload")
                .field("filename", &u.name)
                .finish_non_exhaustive(),
        }
    }
}
impl From<String> for InputFile {
    fn from(value: String) -> Self {
        Self::reference(value)
    }
}
impl From<&str> for InputFile {
    fn from(value: &str) -> Self {
        Self::reference(value)
    }
}
impl Serialize for InputFile {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.wire())
    }
}
impl<'de> Deserialize<'de> for InputFile {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(Self::reference(String::deserialize(d)?))
    }
}
/// Рекурсивное обнаружение вложений, используемое генерируемыми запросами и DTO.
pub trait CollectFiles {
    /// Добавляет локальные загрузки, найденные в этом значении, и вложенные поля.
    ///
    /// # Параметры
    ///
    /// - `files` — буфер локальных вложений multipart-запроса.
    fn collect_files(&self, files: &mut Vec<InputFile>);
}
impl CollectFiles for InputFile {
    fn collect_files(&self, files: &mut Vec<InputFile>) {
        if matches!(self.source, Source::Upload(_)) {
            files.push(self.clone());
        }
    }
}
impl<T: CollectFiles> CollectFiles for Option<T> {
    fn collect_files(&self, files: &mut Vec<InputFile>) {
        if let Some(v) = self {
            v.collect_files(files);
        }
    }
}
impl<T: CollectFiles> CollectFiles for Vec<T> {
    fn collect_files(&self, files: &mut Vec<InputFile>) {
        for v in self {
            v.collect_files(files);
        }
    }
}
impl<T: CollectFiles> CollectFiles for Box<T> {
    fn collect_files(&self, files: &mut Vec<InputFile>) {
        (**self).collect_files(files);
    }
}
/// Источник значения по умолчанию для необязательного поля файла.
macro_rules! none {($($ty:ty),*)=>{$(impl CollectFiles for $ty {fn collect_files(&self,_:&mut Vec<InputFile>){}})*};}
none!(String, bool, i64, f64, crate::api::ChatId);
