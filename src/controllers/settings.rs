use super::*;
use crate::{menu, schedule::escape_html, storage::Storage};

pub struct SettingsController;

#[bot_controller]
impl SettingsController {
    #[command("/settings", description = "Настройки")]
    async fn settings(&self, ctx: Context) -> Result<()> {
        crate::menu::settings(&ctx, None).await
    }
    #[callback("cmd:settings")]
    async fn cb_settings(&self, ctx: Context) -> Result<()> {
        crate::menu::acknowledge(&ctx, None).await;
        edit_settings(&ctx).await
    }
    #[callback("settings:back")]
    async fn cb_settings_back(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        if session.state().await? == Some(FlowState::GroupInput) {
            session.clear().await?;
        }
        crate::menu::acknowledge(&ctx, None).await;
        edit_settings(&ctx).await
    }
    #[callback("settings:toggle_notif")]
    async fn cb_notif(&self, ctx: Context) -> Result<()> {
        ctx.state::<Storage>()?
            .toggle(ctx.user_id()?, "notifications")
            .await
            .map_err(err)?;
        ctx.answer_callback(None).await?;
        edit_settings(&ctx).await
    }
    #[callback("settings:toggle_codes")]
    async fn cb_codes(&self, ctx: Context) -> Result<()> {
        ctx.state::<Storage>()?
            .toggle(ctx.user_id()?, "codes")
            .await
            .map_err(err)?;
        ctx.answer_callback(None).await?;
        edit_settings(&ctx).await
    }
    #[callback("settings:change_group")]
    async fn cb_group(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        prompt_group(&ctx, &session, "settings:back").await
    }
    #[callback("cmd:set_group")]
    async fn cb_set_group(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        prompt_group(&ctx, &session, "cmd:back_to_start").await
    }
    // Routes already present on Telegram messages sent by previous releases.
    #[callback("cmd:rasp")]
    async fn cb_rasp(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        crate::menu::acknowledge(&ctx, None).await;
        crate::menu::home(&ctx, &session, ctx.message().map(|m| m.message_id)).await
    }
    #[callback("cmd:rasp:{page}")]
    async fn cb_rasp_page(
        &self,
        ctx: Context,
        session: Session<FlowState>,
        #[var] page: usize,
    ) -> Result<()> {
        let _ = page;
        crate::menu::acknowledge(&ctx, None).await;
        crate::menu::home(&ctx, &session, ctx.message().map(|m| m.message_id)).await
    }
    #[callback("cmd:back_to_start")]
    async fn cb_main(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        crate::menu::acknowledge(&ctx, None).await;
        crate::menu::home(&ctx, &session, ctx.message().map(|m| m.message_id)).await
    }
    #[command("/alias", description = "Алиас предмета")]
    async fn alias(&self, ctx: Context, #[arg] words: Vec<String>) -> Result<()> {
        let db = ctx.state::<Storage>()?;
        let id = ctx.user_id()?;
        let value = words.join(" ");
        if value.is_empty() {
            let aliases = db.aliases(id).await.map_err(err)?;
            let mut output = String::from("📝 <b>Ваши алиасы:</b>\n");
            for (_, before, after) in aliases {
                output.push_str(&format!(
                    "• {} ➝ <b>{}</b>\n",
                    escape_html(&before),
                    escape_html(&after)
                ));
            }
            output.push_str("\n/alias Математика = Матеша\n/alias remove Математика");
            ctx.reply_html(output).await?;
            return Ok(());
        }
        if let Some(original) = value.strip_prefix("remove ") {
            db.delete_alias(id, original.trim()).await.map_err(err)?;
            ctx.reply("🗑 Алиас удалён").await?;
        } else if let Some((original, new)) = value.split_once('=') {
            if original.trim().chars().count() < 2 || new.trim().chars().count() < 2 {
                ctx.reply("⚠️ Название слишком короткое").await?;
            } else {
                db.set_alias(id, original.trim(), new.trim())
                    .await
                    .map_err(err)?;
                ctx.reply("✅ Алиас сохранён").await?;
            }
        } else {
            ctx.reply("Используй: /alias Старое название = Новое название")
                .await?;
        }
        Ok(())
    }
    #[callback("settings:aliases")]
    async fn cb_aliases(&self, ctx: Context) -> Result<()> {
        ctx.answer_callback(None).await?;
        edit_aliases(&ctx).await
    }
    #[callback("alias:delete:{id}")]
    async fn cb_delete_alias(&self, ctx: Context, #[var] id: i64) -> Result<()> {
        ctx.state::<Storage>()?
            .delete_alias_by_id(ctx.user_id()?, id)
            .await
            .map_err(err)?;
        ctx.answer_callback(Some("Удалено")).await?;
        edit_aliases(&ctx).await
    }
}
async fn edit_settings(ctx: &Context) -> Result<()> {
    menu::settings(ctx, ctx.message().map(|m| m.message_id)).await
}
async fn prompt_group(ctx: &Context, session: &Session<FlowState>, back: &str) -> Result<()> {
    session.start(FlowState::GroupInput).await?;
    ctx.answer_callback(None).await?;
    edit_screen(
        ctx,
        "✍️ Введите номер или название группы, например <i>И-255</i> или <i>255</i>.",
        InlineKeyboardMarkup::new(vec![back_row(back)]),
    )
    .await
}
async fn edit_aliases(ctx: &Context) -> Result<()> {
    let rows = ctx
        .state::<Storage>()?
        .aliases(ctx.user_id()?)
        .await
        .map_err(err)?;
    let mut txt = "⚙️ <b>Ваши алиасы:</b>\n\n".to_owned();
    let mut keyboard = Vec::new();
    if rows.is_empty() {
        txt.push_str("Пока пусто. Добавить замену можно через <code>/alias</code>.");
    }
    for (id, original, new) in rows {
        txt.push_str(&format!(
            "• {} ➝ <b>{}</b>\n",
            escape_html(&original),
            escape_html(&new)
        ));
        keyboard.push(vec![InlineKeyboardButton::callback(
            format!("🗑 {original}"),
            format!("alias:delete:{id}"),
        )
        .style("danger")]);
    }
    keyboard.push(back_row("settings:back"));
    edit_screen(ctx, txt, InlineKeyboardMarkup::new(keyboard)).await
}
