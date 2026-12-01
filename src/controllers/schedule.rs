use super::*;
use crate::schedule::escape_html;
use crate::{
    menu,
    messages::html,
    schedule,
    storage::Storage,
    updater::{self, RefreshLock},
};
use std::time::Instant;

pub struct ScheduleController;

#[bot_controller]
impl ScheduleController {
    #[command("/start", description = "Начало работы")]
    async fn start(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        let db = ctx.state::<Storage>()?;
        db.register(ctx.user_id()?, ctx.chat_id()?)
            .await
            .map_err(err)?;
        menu::home(&ctx, &session, None).await
    }

    #[command("/help", description = "Команды")]
    async fn help(&self, ctx: Context) -> Result<()> {
        let commands = ctx.help_html().await?;
        html(
            &ctx,
            format!("{commands}\n\nЧтобы найти расписание преподавателя, отправь его фамилию."),
        )
        .await
    }

    #[command("/group", aliases = ["/группа"], description = "Выбрать группу")]
    async fn group(
        &self,
        ctx: Context,
        session: Session<FlowState>,
        #[arg] group_name: Vec<String>,
    ) -> Result<()> {
        let input = group_name.join(" ");
        if input.is_empty() {
            session.start(FlowState::GroupInput).await?;
            ctx.reply("✍️ Введите группу (например И-255); /cancel — отмена")
                .await?;
            return Ok(());
        }
        let db = ctx.state::<Storage>()?;
        let all = db.lessons().await.map_err(err)?;
        let matching = schedule::resolve_group(&all, &input);
        let name = match matching.as_slice() {
            [name] => name.clone(),
            [] => {
                ctx.reply("⚠️ Такой группы в расписании нет").await?;
                return Ok(());
            }
            many => {
                ctx.reply(format!("Уточни группу: {}", many.join(", ")))
                    .await?;
                return Ok(());
            }
        };
        db.set_group(ctx.user_id()?, ctx.chat_id()?, &name)
            .await
            .map_err(err)?;
        session.clear().await?;
        ctx.reply(format!("✅ Группа {name} сохранена")).await?;
        Ok(())
    }

    #[command("/rasp", description = "Расписание группы или преподавателя")]
    async fn rasp(
        &self,
        ctx: Context,
        session: Session<FlowState>,
        #[arg] group_or_teacher: Vec<String>,
    ) -> Result<()> {
        let db = ctx.state::<Storage>()?;
        let input = group_or_teacher.join(" ");
        let query = if input.is_empty() {
            db.group_for(ctx.user_id()?)
                .await
                .map_err(err)?
                .unwrap_or_default()
        } else {
            input
        };
        if query.is_empty() {
            return menu::home(&ctx, &session, None).await;
        }
        if !menu::group_text(&ctx, &query).await? {
            menu::teacher_text(&ctx, &query, false).await?;
        }
        Ok(())
    }

    #[command("/teacher", description = "Поиск пар по преподавателю")]
    async fn teacher(
        &self,
        ctx: Context,
        session: Session<FlowState>,
        #[arg] name: Vec<String>,
    ) -> Result<()> {
        let query = name.join(" ");
        if query.trim().is_empty() {
            session.start(FlowState::TeacherInput).await?;
            ctx.reply(TEACHER_PROMPT).await?;
        } else if teacher_search(&ctx, query.trim(), true).await?
            && session.state().await? == Some(FlowState::TeacherInput)
        {
            session.clear().await?;
        }
        Ok(())
    }

    #[state(FlowState::TeacherInput)]
    async fn teacher_input(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        let Some(query) = ctx.text().map(str::trim).filter(|name| !name.is_empty()) else {
            ctx.reply(TEACHER_PROMPT).await?;
            return Ok(());
        };
        if teacher_search(&ctx, query, true).await? {
            session.clear().await?;
        }
        Ok(())
    }

    #[event(EventType::Message)]
    async fn teacher_text(&self, ctx: Context) -> Result<()> {
        if let Some(query) = ctx
            .text()
            .map(str::trim)
            .filter(|text| looks_like_teacher_name(text))
        {
            teacher_search(&ctx, query, false).await?;
        }
        Ok(())
    }

    #[command("/bells", description = "Расписание звонков")]
    async fn bells(&self, ctx: Context) -> Result<()> {
        let db = ctx.state::<Storage>()?;
        let bells = db.previous_bells().await.map_err(err)?.unwrap_or_default();
        html(
            &ctx,
            if bells.is_empty() {
                "Звонки ещё не загружены".into()
            } else {
                format!("🔔 <b>Звонки</b>\n{}", schedule::escape_html(&bells))
            },
        )
        .await
    }

    #[permission("admin")]
    #[command("/update", description = "Обновить расписание (администратор)")]
    async fn update(&self, ctx: Context) -> Result<()> {
        let db = ctx.state::<Storage>()?;
        let page_url = ctx.state::<Config>()?.nyagram.schedule_url.clone();
        let lock = ctx.state::<RefreshLock>()?;
        let _guard = lock.mutex.lock().await;
        match updater::refresh(&db, &page_url, Some(&ctx.bot), true).await {
            Ok(result) => {
                ctx.reply(format!("✅ {result}")).await?;
            }
            Err(error) => {
                ctx.reply(format!("❌ Ошибка: {error:#}")).await?;
            }
        }
        Ok(())
    }

    #[state(FlowState::GroupInput)]
    async fn group_input(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        let raw = ctx.text().unwrap_or("").trim();
        if raw.is_empty() {
            ctx.reply("Введите название группы текстом").await?;
            return Ok(());
        }
        let db = ctx.state::<Storage>()?;
        let all = db.lessons().await.map_err(err)?;
        let matching = crate::schedule::resolve_group(&all, raw);
        match matching.as_slice() {
            [group] => {
                db.set_group(ctx.user_id()?, ctx.chat_id()?, group)
                    .await
                    .map_err(err)?;
                session.clear().await?;
                ctx.reply_html(format!(
                    "✅ Группа <b>{}</b> сохранена. /rasp",
                    escape_html(group)
                ))
                .await?;
            }
            [] => {
                ctx.reply("⚠️ Группа не найдена, попробуйте ещё раз")
                    .await?;
            }
            many => {
                ctx.reply(format!("Уточните группу: {}", many.join(", ")))
                    .await?;
            }
        }
        Ok(())
    }
    #[command("/cancel", description = "Отменить действие")]
    async fn cancel(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        session.clear().await?;
        ctx.reply("🚫 Отменено").await?;
        Ok(())
    }

    #[command("/stats", description = "Статистика бота")]
    async fn stats(&self, ctx: Context) -> Result<()> {
        let (users, lessons, checked, updated) =
            ctx.state::<Storage>()?.stats().await.map_err(err)?;
        let elapsed = ctx.state::<Instant>()?.elapsed().as_secs();
        ctx.reply_html(format!("📊 <b>Статистика бота</b>\n\n👥 Пользователей: <b>{users}</b>\n📅 Записей уроков: <b>{lessons}</b>\n🕵️ Последняя проверка: <b>{}</b>\n💾 Последнее обновление: <b>{}</b>\n⏱ Аптайм: <b>{} ч {} мин</b>", checked.unwrap_or_else(|| "—".into()), updated.unwrap_or_else(|| "—".into()), elapsed / 3600, (elapsed % 3600)/60)).await?;
        Ok(())
    }
}
const TEACHER_PROMPT: &str =
    "Отправь фамилию преподавателя, например Рябцев. Для отмены — /cancel.";

fn looks_like_teacher_name(text: &str) -> bool {
    let letters = text.chars().filter(|ch| ch.is_alphabetic()).count();
    (3..=80).contains(&letters)
        && text.chars().count() <= 80
        && text.split_whitespace().count() <= 3
        && text
            .chars()
            .all(|ch| ch.is_alphabetic() || matches!(ch, ' ' | '-' | '.' | '‐' | '‑'))
}

async fn teacher_search(ctx: &Context, query: &str, report_miss: bool) -> Result<bool> {
    menu::teacher_text(ctx, query, !report_miss).await
}

#[cfg(test)]
mod tests {
    use super::looks_like_teacher_name;

    #[test]
    fn name_detection_skips_commands() {
        assert!(looks_like_teacher_name("Рябцев Д.А."));
        assert!(!looks_like_teacher_name("/teacher Рябцев"));
        assert!(!looks_like_teacher_name("И-255"));
    }
}
