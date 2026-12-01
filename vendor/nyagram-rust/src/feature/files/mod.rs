use crate::{
    api::{methods::GetFile, Bot},
    *,
};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;
/// Загружает файлы Telegram с ограничением по байтам и временным файлом.
pub struct FileService {
    /// Клиент для получения сведений о файле и его скачивания.
    bot: Bot,
    /// Предельный размер скачиваемого файла в байтах.
    max_bytes: u64,
}
impl FileService {
    /// Устанавливает максимально допустимое количество байтов для каждой загрузки.
    ///
    /// # Параметры
    ///
    /// - `bot` — клиент Telegram, через который выполняются запросы.
    /// - `max_bytes` — предельно допустимый размер файла в байтах.
    ///
    /// # Возвращаемое значение
    ///
    /// Сервис скачивания с заданным ограничением размера.
    pub fn new(bot: Bot, max_bytes: u64) -> Result<Self> {
        if max_bytes == 0 {
            return Err(Error::Configuration("file limit must be positive".into()));
        }
        Ok(Self { bot, max_bytes })
    }
    /// Решает идентификатор файла Telegram и передает файл в пункт назначения.
    ///
    /// # Параметры
    ///
    /// - `file_id` — идентификатор файла Telegram.
    /// - `destination` — локальный путь, по которому сохраняется скачанный файл.
    ///
    /// # Возвращаемое значение
    ///
    /// Локальный путь файла после успешного скачивания.
    pub async fn download(
        &self,
        file_id: impl Into<String>,
        destination: impl AsRef<Path>,
    ) -> Result<PathBuf> {
        let file = self.bot.execute(GetFile::new(file_id.into())).await?;
        let path = file
            .file_path
            .ok_or(Error::MissingContext("Telegram file path"))?;
        self.download_path(&path, destination).await
    }
    /// Загружает серверный путь файла.
    ///
    /// Пункт назначения заменяется после того, как ответ был написан и синхронизирован. Пустой ответ или
    /// ответ по настроенному пределу размера возвращает ошибку.
    ///
    /// # Параметры
    ///
    /// - `path` — путь к файлу, полученный из ответа Bot API.
    /// - `destination` — локальный путь, по которому сохраняется скачанный файл.
    ///
    /// # Возвращаемое значение
    ///
    /// Локальный путь файла после успешного скачивания.
    pub async fn download_path(
        &self,
        path: &str,
        destination: impl AsRef<Path>,
    ) -> Result<PathBuf> {
        let destination = destination.as_ref().to_owned();
        let parent = destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .to_owned();
        let (selected, mut response) = self.bot.file_response(path).await?;
        if response
            .content_length()
            .is_some_and(|n| n > self.max_bytes)
        {
            return Err(Error::Configuration("download exceeds file limit".into()));
        }
        tokio::fs::create_dir_all(&parent).await?;
        let temporary =
            tokio::task::spawn_blocking(move || tempfile::NamedTempFile::new_in(parent))
                .await
                .map_err(|e| Error::Task(e.to_string()))??;
        let stdfile = temporary.reopen()?;
        let mut output = tokio::fs::File::from_std(stdfile);
        let mut written = 0u64;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| self.bot.transport_error(&selected, error))?
        {
            written = written
                .checked_add(chunk.len() as u64)
                .ok_or_else(|| Error::Configuration("download size overflow".into()))?;
            if written > self.max_bytes {
                return Err(Error::Configuration("download exceeds file limit".into()));
            }
            output.write_all(&chunk).await?;
        }
        if written == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "download response is empty",
            )
            .into());
        }
        output.sync_all().await?;
        drop(output);
        let result = destination.clone();
        tokio::task::spawn_blocking(move || temporary.persist(destination))
            .await
            .map_err(|e| Error::Task(e.to_string()))?
            .map_err(|e| Error::Io(e.error))?;
        Ok(result)
    }
}
