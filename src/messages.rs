use nyagram::{
    api::{objects::message::LinkPreviewOptions, Message},
    prelude::*,
};

const MESSAGE_FOOTER: &str = concat!(
    "➖➖➖➖➖➖➖➖➖➖\n",
    r#"<i>Sponsored by <a href="https://t.me/vpnka_official_bot?start=utm_rasp">VPN-KA</a> (<a href="https://t.me/vpnka_official">Канал</a>)</i>"#,
    "\n",
    r#"<i>Powered by <a href="https://github.com/kaleert/nyagram">Nyagram</a></i>"#,
);

pub fn with_footer(text: &str) -> String {
    format!("{}\n\n{MESSAGE_FOOTER}", text.trim_end())
}

pub fn html_message(chat: i64, text: impl Into<String>) -> SendMessage {
    SendMessage::new(text.into())
        .chat_id(chat)
        .parse_mode("HTML")
        .link_preview_options(LinkPreviewOptions::new().is_disabled(true))
}

fn html_reply(ctx: &Context, text: impl Into<String>) -> Result<SendMessage> {
    let mut request = html_message(ctx.chat_id()?, text);
    if let Some(topic) = ctx.topic_id() {
        request = request.message_thread_id(topic);
    }
    Ok(request)
}

pub async fn reply_keyboard(
    ctx: &Context,
    text: &str,
    keyboard: InlineKeyboardMarkup,
) -> Result<Message> {
    if text.ends_with(MESSAGE_FOOTER) {
        return Ok(ctx
            .bot
            .execute(html_reply(ctx, text)?.reply_markup(keyboard))
            .await?);
    }
    ctx.reply_keyboard(text, keyboard).await
}

pub fn chunks_with_footer(text: &str) -> Vec<String> {
    // Leave room for the footer within Telegram's 4096-character limit.
    let mut parts = chunks(text, 3500);
    if let Some(last) = parts.last_mut() {
        *last = with_footer(last);
    }
    parts
}

pub async fn html(ctx: &Context, value: impl Into<String>) -> Result<()> {
    let parts = chunks_with_footer(&value.into());
    if let Some((last, preceding)) = parts.split_last() {
        for part in preceding {
            ctx.reply_html(part).await?;
        }
        ctx.bot.execute(html_reply(ctx, last)?).await?;
    }
    Ok(())
}
fn chunks(text: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for line in text.split_inclusive('\n') {
        if cur.len() + line.len() > max && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if line.len() <= max {
            cur.push_str(line);
        } else {
            // Oversized input: do not split potentially active HTML tags.
            cur.push_str("…\n");
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
