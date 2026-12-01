//! Общая проверка для типовых запросов Bot API.

use super::{
    meta::input_file::Source,
    methods::SendPoll,
    objects::{EphemeralMessageParameters, InputMedia, ReactionType},
    ChatId, CollectFiles, Error, ForumIconColor, InputFile,
    InputMediaAudioOrInputMediaDocumentOrInputMediaLivePhotoOrInputMediaPhotoOrInputMediaVideo as AlbumItem,
    Result,
};

/// Проверяет длину подаваемого значения в единицах кода UTF-16.
///
/// # Параметры
///
/// - `value` — текст, длина которого проверяется.
/// - `min` — нижняя включительная граница.
/// - `max` — верхняя включительная граница.
/// - `field` — имя поля для сообщения об ошибке.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub fn text(value: Option<&str>, min: usize, max: usize, field: &str) -> Result<()> {
    if let Some(value) = value {
        let count = value.encode_utf16().count();
        if !(min..=max).contains(&count) {
            return Err(Error::Configuration(format!(
                "{field} needs {min}-{max} UTF-16 code units"
            )));
        }
    }
    Ok(())
}

/// Проверяет наличие и длину текста с учётом режима форматирования.
///
/// # Параметры
///
/// - `value` — текст, длина которого проверяется.
/// - `parse_mode` — необязательный режим форматирования текста Telegram.
/// - `min` — нижняя включительная граница.
/// - `max` — верхняя включительная граница.
/// - `field` — имя поля для сообщения об ошибке.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn formatted_text(
    value: Option<&str>,
    parse_mode: Option<&str>,
    min: usize,
    max: usize,
    field: &str,
) -> Result<()> {
    // Telegram checks the final length after parsing the supplied markup.
    if parse_mode.is_some_and(|mode| !mode.is_empty()) && value.is_some_and(|text| !text.is_empty())
    {
        return Ok(());
    }
    text(value, min, max, field)
}

/// Проверяет пустую строку и пробельные символы по правилам Java String.isBlank.
///
/// # Параметры
///
/// - `value` — строка для проверки на пустоту или пробельные символы.
///
/// # Возвращаемое значение
///
/// Значение `true`, если строка пуста или содержит только пробельные символы по правилам Java.
pub(crate) fn java_blank(value: &str) -> bool {
    // Java String.isBlank excludes nonbreaking spaces.
    value.chars().all(|character| {
        matches!(
            character,
            '\u{0009}'..='\u{000d}' | '\u{001c}'..='\u{0020}' | '\u{1680}'
                | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200a}' | '\u{2028}'
                | '\u{2029}' | '\u{205f}' | '\u{3000}'
        )
    })
}

/// Проверяет, что указан чат или непустой идентификатор гостевого callback-запроса.
///
/// # Параметры
///
/// - `chat` — идентификатор чата, к которому относится операция.
/// - `parameters` — параметры гостевого сообщения, в том числе идентификатор callback-запроса.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn ephemeral_chat(
    chat: Option<&ChatId>,
    parameters: Option<&EphemeralMessageParameters>,
) -> Result<()> {
    if chat.is_none()
        && parameters
            .and_then(|value| value.callback_query_id.as_deref())
            .is_none_or(java_blank)
    {
        return Err(Error::Configuration(
            "chat_id is required unless an ephemeral callback query is supplied".into(),
        ));
    }
    Ok(())
}

/// Проверяет диапазоны размера пакета и времени ожидания getUpdates.
///
/// # Параметры
///
/// - `limit` — запрошенный максимальный размер пакета обновлений.
/// - `timeout` — время ожидания обновлений в секундах.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn polling(limit: Option<i64>, timeout: Option<i64>) -> Result<()> {
    if limit.is_some_and(|value| !(1..=100).contains(&value)) {
        return Err(Error::Configuration(
            "getUpdates limit must be 1 to 100".into(),
        ));
    }
    if timeout.is_some_and(|value| value < 0) {
        return Err(Error::Configuration(
            "getUpdates timeout cannot be negative".into(),
        ));
    }
    Ok(())
}

/// Проверяет выбор сообщения в чате либо сообщения, отправленного через inline-режим.
///
/// # Параметры
///
/// - `chat` — идентификатор чата, к которому относится операция.
/// - `message` — идентификатор сообщения внутри указанного чата.
/// - `inline` — идентификатор сообщения, отправленного через inline-режим.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn edit_target(
    chat: Option<&ChatId>,
    message: Option<i64>,
    inline: Option<&str>,
) -> Result<()> {
    match (chat, message, inline) {
        (Some(ChatId::Username(name)), Some(_), None) if name.is_empty() => {
            Err(Error::Configuration("chat_id cannot be empty".into()))
        }
        (Some(_), Some(_), None) => Ok(()),
        (None, None, Some(id)) if !id.is_empty() => Ok(()),
        (chat, message, Some(_)) if chat.is_some() || message.is_some() => {
            Err(Error::Configuration(
                "cannot provide both inline_message_id and chat_id or message_id".into(),
            ))
        }
        _ => Err(Error::Configuration(
            "provide a nonempty inline_message_id or chat_id and message_id".into(),
        )),
    }
}

/// Проверяет, что запрос редактирования содержит обычный или форматированный текст.
///
/// # Параметры
///
/// - `text` — необязательный обычный текст для редактирования.
/// - `rich` — признак наличия форматированного содержимого сообщения.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn edit_content(text: Option<&str>, rich: bool) -> Result<()> {
    if text.is_none() && !rich {
        return Err(Error::Configuration("provide text or rich_message".into()));
    }
    Ok(())
}

/// Проверяет вопрос, варианты ответа и согласованность настроек опроса.
///
/// # Параметры
///
/// - `request` — параметры запроса отправки опроса.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn poll(request: &SendPoll) -> Result<()> {
    let quiz = match request.kind.as_deref().unwrap_or("regular") {
        "regular" => false,
        "quiz" => true,
        _ => {
            return Err(Error::Configuration(
                "poll type must be regular or quiz".into(),
            ))
        }
    };
    if let Some(question) = &request.question {
        poll_text(
            question,
            request.question_parse_mode.as_deref(),
            300,
            "question",
        )?;
    }
    let options = request.options.as_deref().unwrap_or_default();
    if !(1..=12).contains(&options.len()) {
        return Err(Error::Configuration("poll needs 1 to 12 options".into()));
    }
    for option in options {
        poll_text(
            &option.text,
            option.text_parse_mode.as_deref(),
            100,
            "option text",
        )?;
    }
    let correct = request.correct_option_ids.as_deref().unwrap_or_default();
    if quiz && correct.is_empty() {
        return Err(Error::Configuration("quiz needs correct_option_ids".into()));
    }
    if correct
        .iter()
        .any(|id| !(0..options.len() as i64).contains(id))
        || correct.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(Error::Configuration(
            "correct_option_ids must be strictly increasing, valid option indices".into(),
        ));
    }
    if let Some(period) = request.open_period {
        if request.close_date.is_some() {
            return Err(Error::Configuration(
                "open_period cannot be combined with close_date".into(),
            ));
        }
        if !(5..=2_628_000).contains(&period) {
            return Err(Error::Configuration(
                "poll open_period must be 5 to 2628000 seconds".into(),
            ));
        }
    }
    if request.allow_adding_options == Some(true) && (quiz || request.is_anonymous != Some(false)) {
        return Err(Error::Configuration(
            "allow_adding_options requires a non-anonymous regular poll".into(),
        ));
    }
    Ok(())
}

/// Проверяет состав реакций на сообщение и ограничения для каждого типа реакции.
///
/// # Параметры
///
/// - `reactions` — реакции, которые передаются Telegram.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn message_reactions(reactions: &[ReactionType]) -> Result<()> {
    let field = match reactions {
        [] => return Ok(()),
        [ReactionType::ReactionTypeEmoji(reaction)] if reaction.emoji.is_empty() => "emoji",
        [ReactionType::ReactionTypeCustomEmoji(reaction)]
            if reaction.custom_emoji_id.is_empty() =>
        {
            "custom_emoji_id"
        }
        [ReactionType::ReactionTypePaid(_)] => {
            return Err(Error::Configuration(
                "bots cannot use paid reactions".into(),
            ));
        }
        [_] => return Ok(()),
        _ => {
            return Err(Error::Configuration(
                "bots can set at most one reaction".into(),
            ))
        }
    };
    Err(Error::Configuration(format!(
        "reaction {field} cannot be empty"
    )))
}

/// Проверяет длину текста опроса с учётом режима разметки.
///
/// # Параметры
///
/// - `value` — текст, длина которого проверяется.
/// - `parse_mode` — необязательный режим форматирования текста Telegram.
/// - `max` — верхняя включительная граница.
/// - `field` — имя поля для сообщения об ошибке.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
fn poll_text(value: &str, parse_mode: Option<&str>, max: usize, field: &str) -> Result<()> {
    // With a parse mode, Telegram applies the length limit to the parsed text.
    if value.is_empty()
        || (parse_mode.is_none_or(str::is_empty) && value.chars().take(max + 1).count() > max)
    {
        return Err(Error::Configuration(format!(
            "poll {field} must contain 1 to {max} characters"
        )));
    }
    Ok(())
}

/// Проверяет диапазоны координат, заданных в запросе.
///
/// # Параметры
///
/// - `latitude` — необязательная широта в градусах, от −90 до 90.
/// - `longitude` — необязательная долгота в градусах, от −180 до 180.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn coordinates(latitude: Option<f64>, longitude: Option<f64>) -> Result<()> {
    if latitude.is_some_and(|value| !(-90.0..=90.0).contains(&value)) {
        return Err(Error::Configuration(
            "latitude must be finite and within -90 to 90".into(),
        ));
    }
    if longitude.is_some_and(|value| !(-180.0..=180.0).contains(&value)) {
        return Err(Error::Configuration(
            "longitude must be finite and within -180 to 180".into(),
        ));
    }
    Ok(())
}

/// Проверяет радиус точности, направление движения и радиус уведомления о приближении.
///
/// # Параметры
///
/// - `accuracy` — горизонтальная точность координат в метрах.
/// - `heading` — заголовок списка доступных команд.
/// - `proximity_radius` — радиус уведомления о приближении в метрах.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn live_location_parameters(
    accuracy: Option<f64>,
    heading: Option<i64>,
    proximity_radius: Option<i64>,
) -> Result<()> {
    if accuracy.is_some_and(|value| !(0.0..=1500.0).contains(&value)) {
        return Err(Error::Configuration(
            "horizontal_accuracy must be 0 to 1500 metres".into(),
        ));
    }
    if heading.is_some_and(|value| !(1..=360).contains(&value)) {
        return Err(Error::Configuration(
            "heading must be 1 to 360 degrees".into(),
        ));
    }
    if proximity_radius.is_some_and(|value| !(1..=100_000).contains(&value)) {
        return Err(Error::Configuration(
            "proximity_alert_radius must be 1 to 100000 metres".into(),
        ));
    }
    Ok(())
}

/// Проверяет допустимую продолжительность трансляции местоположения.
///
/// # Параметры
///
/// - `period` — продолжительность трансляции в секундах.
/// - `ephemeral` — признак отправки гостевого сообщения.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn send_location_period(period: i64, ephemeral: bool) -> Result<()> {
    if period == 0 {
        return Ok(());
    }
    if ephemeral {
        return Err(Error::Configuration(
            "ephemeral location live_period must be zero".into(),
        ));
    }
    if !(60..=86_400).contains(&period) && period != i64::from(i32::MAX) {
        return Err(Error::Configuration(
            "live_period must be zero, 60 to 86400 seconds, or 2147483647".into(),
        ));
    }
    Ok(())
}

/// Проверяет длину и набор символов секретного токена webhook.
///
/// # Параметры
///
/// - `value` — проверяемый секрет webhook.
///
/// # Возвращаемое значение
///
/// Значение `true` для секрета длиной от 1 до 256 байтов из ASCII-букв, цифр, дефисов и
/// подчёркиваний.
pub(crate) fn valid_webhook_secret(value: &str) -> bool {
    (1..=256).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Проверяет параметры регистрации webhook перед отправкой запроса.
///
/// # Параметры
///
/// - `value` — адрес webhook, передаваемый Telegram.
/// - `secret` — необязательный секрет входящих запросов Telegram.
/// - `connections` — необязательный предел одновременных подключений Telegram.
/// - `allow_local` — разрешить правила локального сервера Bot API для адреса и числа соединений.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn webhook_registration(
    value: &str,
    secret: Option<&str>,
    connections: Option<i64>,
    allow_local: bool,
) -> Result<()> {
    let url = reqwest::Url::parse(value)
        .map_err(|_| Error::Configuration("invalid webhook URL".into()))?;
    if !(url.scheme() == "https" || (allow_local && url.scheme() == "http"))
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        let scheme = if allow_local { "HTTP(S)" } else { "HTTPS" };
        return Err(Error::Configuration(format!(
            "webhook URL must use {scheme} without credentials or fragment"
        )));
    }
    if secret.is_some_and(|value| !valid_webhook_secret(value)) {
        return Err(Error::Configuration(
            "webhook secret must contain 1-256 ASCII letters, digits, _ or -".into(),
        ));
    }
    let max = if allow_local { 100_000 } else { 100 };
    if connections.is_some_and(|value| !(1..=max).contains(&value)) {
        return Err(Error::Configuration(format!(
            "webhook max_connections must be 1-{max}"
        )));
    }
    Ok(())
}

/// Проверяет число, уникальность и при необходимости порядок идентификаторов сообщений.
///
/// # Параметры
///
/// - `ids` — идентификаторы сообщений в порядке запроса.
/// - `ordered` — потребовать строго возрастающий порядок идентификаторов.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn message_batch(ids: &[i64], ordered: bool) -> Result<()> {
    if !(1..=100).contains(&ids.len()) {
        return Err(Error::Configuration(
            "message_ids must contain 1 to 100 IDs".into(),
        ));
    }
    if ordered && ids.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(Error::Configuration(
            "message_ids must be strictly increasing".into(),
        ));
    }
    Ok(())
}

/// Проверяет, что ссылка на файл не пуста, и пропускает локальные вложения.
///
/// # Параметры
///
/// - `file` — файловая ссылка или локальное вложение.
/// - `field` — имя поля для сообщения об ошибке.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn nonempty_file_reference(file: &InputFile, field: &str) -> Result<()> {
    if matches!(&file.source, Source::Reference(value) if value.is_empty()) {
        return Err(Error::Configuration(format!(
            "{field} file ID or URL cannot be empty"
        )));
    }
    Ok(())
}

/// Проверяет вложение при редактировании медиа и ограничения на загрузку в inline-режиме.
///
/// # Параметры
///
/// - `media` — медиа, передаваемое в запросе.
/// - `inline` — идентификатор сообщения, отправленного через inline-режим.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn edited_media(media: &InputMedia, inline: bool) -> Result<()> {
    let file = match media {
        InputMedia::InputMediaAnimation(value) => &value.media,
        InputMedia::InputMediaAudio(value) => &value.media,
        InputMedia::InputMediaDocument(value) => &value.media,
        InputMedia::InputMediaPhoto(value) => &value.media,
        InputMedia::InputMediaVideo(value) => &value.media,
        InputMedia::InputMediaLivePhoto(value) => {
            nonempty_file_reference(&value.photo, "media photo")?;
            &value.media
        }
    };
    nonempty_file_reference(file, "media")?;
    if inline {
        let mut uploads = Vec::new();
        media.collect_files(&mut uploads);
        if !uploads.is_empty() {
            return Err(Error::Configuration(
                "inline media edits cannot upload new files".into(),
            ));
        }
    }
    Ok(())
}

/// Проверяет, входит ли цвет значка темы в палитру Telegram.
///
/// # Параметры
///
/// - `color` — цвет значка темы форума Telegram.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn forum_icon_color(color: i64) -> Result<()> {
    if ![
        ForumIconColor::Blue,
        ForumIconColor::Yellow,
        ForumIconColor::Violet,
        ForumIconColor::Green,
        ForumIconColor::Rose,
        ForumIconColor::Red,
    ]
    .into_iter()
    .any(|allowed| i64::from(allowed) == color)
    {
        return Err(Error::Configuration(
            "unsupported forum topic icon_color".into(),
        ));
    }
    Ok(())
}

/// Проверяет размер альбома, совместимость типов медиа и содержимое каждого элемента.
///
/// # Параметры
///
/// - `media` — медиа, передаваемое в запросе.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
/// возвращается как ошибка.
pub(crate) fn media_album(media: &[AlbumItem]) -> Result<()> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Audio,
        Document,
        Visual,
    }
    if !(2..=10).contains(&media.len()) {
        return Err(Error::Configuration("media group needs 2-10 items".into()));
    }
    let mut album_kind = None;
    for item in media {
        let (kind, file) = match item {
            AlbumItem::InputMediaAudio(value) => (Kind::Audio, &value.media),
            AlbumItem::InputMediaDocument(value) => (Kind::Document, &value.media),
            AlbumItem::InputMediaPhoto(value) => (Kind::Visual, &value.media),
            AlbumItem::InputMediaVideo(value) => (Kind::Visual, &value.media),
            AlbumItem::InputMediaLivePhoto(value) => {
                nonempty_file_reference(&value.photo, "media photo")?;
                (Kind::Visual, &value.media)
            }
        };
        nonempty_file_reference(file, "media")?;
        if *album_kind.get_or_insert(kind) != kind {
            return Err(Error::Configuration(
                "media groups with audio or documents must contain only that type".into(),
            ));
        }
    }
    Ok(())
}

/// Ограничения размера виджета HTML и полезных нагрузок.
pub struct WidgetLimits;
impl WidgetLimits {
    /// Проверяет длину байта необязательной строки UTF-8.
    ///
    /// # Параметры
    ///
    /// - `value` — текст, длина которого проверяется.
    /// - `min` — нижняя включительная граница.
    /// - `max` — верхняя включительная граница.
    /// - `field` — имя поля для сообщения об ошибке.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
    /// возвращается как ошибка.
    pub fn utf8(value: Option<&str>, min: usize, max: usize, field: &str) -> Result<()> {
        match value {
            Some(v) if !(min..=max).contains(&v.len()) => Err(Error::Configuration(format!(
                "{field} needs {min}-{max} UTF-8 bytes"
            ))),
            None if min > 0 => Err(Error::Configuration(format!("missing {field}"))),
            _ => Ok(()),
        }
    }
    /// Проверяет как сырой, так и zlib-сжатый размер виджета HTML.
    ///
    /// # Параметры
    ///
    /// - `value` — исходная HTML-разметка виджета.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
    /// возвращается как ошибка.
    pub fn html(value: &str) -> Result<()> {
        Self::utf8(Some(value), 1, 32768, "html")?;
        let mut compressor = flate2::Compress::new(flate2::Compression::best(), true);
        let mut compressed = [0u8; 4097];
        let result = compressor
            .compress(
                value.as_bytes(),
                &mut compressed,
                flate2::FlushCompress::Finish,
            )
            .map_err(|_| Error::Configuration("cannot validate widget compression".into()))?;
        if result != flate2::Status::StreamEnd || compressor.total_out() > 4096 {
            return Err(Error::Configuration(
                "widget HTML exceeds 4096 zlib-compressed bytes".into(),
            ));
        }
        Ok(())
    }
}
