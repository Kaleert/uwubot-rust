use serde::{Deserialize, Serialize};
/// Показатели активности, которые боты могут отображать в чате.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatAction {
    /// Подготовка текстового ответа.
    Typing,
    /// Загрузить фотографию.
    UploadPhoto,
    /// Запись видео.
    RecordVideo,
    /// Загрузить видео.
    UploadVideo,
    /// Запись голосового сообщения.
    RecordVoice,
    /// Загрузить голосовое сообщение.
    UploadVoice,
    /// Загрузить документ.
    UploadDocument,
    /// Выбираем наклейку.
    ChooseSticker,
    /// Ищу место для встречи.
    FindLocation,
    /// Запись видеозаписи.
    RecordVideoNote,
    /// Загрузить видеозапись.
    UploadVideoNote,
}
impl ChatAction {
    /// Возвращает значение провода, принятое `sendChatAction`.
    ///
    /// # Возвращаемое значение
    ///
    /// Строковое значение действия, которое принимает метод `sendChatAction`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Typing => "typing",
            Self::UploadPhoto => "upload_photo",
            Self::RecordVideo => "record_video",
            Self::UploadVideo => "upload_video",
            Self::RecordVoice => "record_voice",
            Self::UploadVoice => "upload_voice",
            Self::UploadDocument => "upload_document",
            Self::ChooseSticker => "choose_sticker",
            Self::FindLocation => "find_location",
            Self::RecordVideoNote => "record_video_note",
            Self::UploadVideoNote => "upload_video_note",
        }
    }
}
impl From<ChatAction> for String {
    fn from(action: ChatAction) -> Self {
        action.as_str().into()
    }
}
