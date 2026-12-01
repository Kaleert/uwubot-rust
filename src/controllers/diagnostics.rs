use super::err;
use crate::{
    messages, parser, schedule,
    storage::Storage,
    updater::{self, RefreshLock},
};
use nyagram::{
    api::{methods::SendDocument, InputFile},
    prelude::*,
};
use std::time::Duration;
use url::Url;

const HELP: &str = "/test parser <URL> — проверить парсинг группы\n/test broadcast <URL> — предпросмотр уведомления\n/test dump <URL> — скачать структуру листа\n/test clear — очистить текущее расписание";

pub struct DiagnosticsController;

#[bot_controller]
impl DiagnosticsController {
    #[permission("admin")]
    #[command("/test", description = "Инструменты администратора")]
    async fn help(&self, ctx: Context, #[arg] unknown: Vec<String>) -> Result<()> {
        let reply = if unknown.is_empty() {
            HELP.to_owned()
        } else {
            format!("Неизвестная команда.\n\n{HELP}")
        };
        ctx.reply(reply).await?;
        Ok(())
    }

    #[permission("admin")]
    #[command("/test parser", description = "Проверить парсинг файла")]
    async fn parse(&self, ctx: Context, #[arg] url: String) -> Result<()> {
        preview(&ctx, &url, false).await
    }

    #[permission("admin")]
    #[command("/test broadcast", aliases = ["/tb"], description = "Предпросмотр уведомления")]
    async fn broadcast(&self, ctx: Context, #[arg] url: String) -> Result<()> {
        preview(&ctx, &url, true).await
    }

    #[permission("admin")]
    #[command("/test dump", description = "Дамп первого листа Excel")]
    async fn dump(&self, ctx: Context, #[arg] url: String) -> Result<()> {
        let Some(dump) = inspect(&ctx, &url, parser::diagnostic_dump).await? else {
            return Ok(());
        };
        let file = InputFile::bytes("schedule_dump.txt", dump.into_bytes())?;
        let mut request = SendDocument::new(file)
            .chat_id(ctx.chat_id()?)
            .caption("📊 Дамп структуры Excel");
        if let Some(topic) = ctx.topic_id() {
            request = request.message_thread_id(topic);
        }
        ctx.bot.execute(request).await?;
        Ok(())
    }

    #[permission("admin")]
    #[command("/test clear", description = "Очистить текущее расписание")]
    async fn clear(&self, ctx: Context) -> Result<()> {
        let db = ctx.state::<Storage>()?;
        let lock = ctx.state::<RefreshLock>()?;
        let _guard = lock.mutex.lock().await;
        let count = db.clear_lessons().await.map_err(err)?;
        ctx.reply(format!(
            "🗑 Текущее расписание очищено. Удалено записей: {count}"
        ))
        .await?;
        Ok(())
    }
}

fn excel_url(input: &str) -> anyhow::Result<Url> {
    let candidate = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let url = Url::parse(&candidate)?;
    anyhow::ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none(),
        "Укажите HTTP(S)-ссылку без логина и пароля"
    );
    Ok(url)
}

async fn inspect<T: Send + 'static>(
    ctx: &Context,
    input: &str,
    transform: fn(&[u8]) -> anyhow::Result<T>,
) -> Result<Option<T>> {
    let url = match excel_url(input) {
        Ok(url) => url,
        Err(_) => {
            ctx.reply("❌ Укажите HTTP(S)-ссылку на файл XLS или XLSX.")
                .await?;
            return Ok(None);
        }
    };
    let result = async {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(40))
            .build()?;
        let bytes = updater::download(&client, url.as_str()).await?;
        tokio::task::spawn_blocking(move || transform(&bytes)).await?
    }
    .await;
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) => {
            ctx.reply(format!("❌ Не удалось обработать файл Excel. {error:#}"))
                .await?;
            Ok(None)
        }
    }
}

async fn preview(ctx: &Context, url: &str, diff: bool) -> Result<()> {
    let db = ctx.state::<Storage>()?;
    let Some(group) = db
        .group_for(ctx.user_id()?)
        .await
        .map_err(err)?
        .filter(|name| !name.is_empty())
    else {
        ctx.reply("Сначала выберите группу через /group.").await?;
        return Ok(());
    };
    let Some(bundle) = inspect(ctx, url, parser::parse_workbook).await? else {
        return Ok(());
    };
    let new = schedule::for_group(&bundle.lessons, &group);
    if new.is_empty() {
        ctx.reply(format!("В файле нет расписания группы {group}."))
            .await?;
        return Ok(());
    }
    let text = if diff {
        let old = schedule::for_group(&db.lessons().await.map_err(err)?, &group);
        match updater::change_message(&group, &old, &new) {
            Some(change) => format!("📩 <b>Предпросмотр уведомления</b>\n\n{change}"),
            None => "✅ Изменений нет.".to_owned(),
        }
    } else {
        schedule::format_user_schedule(
            &new,
            &group,
            false,
            &Default::default(),
            true,
            bundle.week_start,
        )
    };
    messages::html(ctx, text).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, register_controllers};
    use nyagram::api::{Chat, Message, User};

    #[test]
    fn accepts_encoded_urls_and_adds_https_when_missing() {
        let encoded = "https://edu.tatar.ru/files/14%20%D0%BD%D0%B5%D0%B4%D0%B5%D0%BB%D1%8F.xls";
        assert_eq!(excel_url(encoded).unwrap().as_str(), encoded);
        assert_eq!(
            excel_url("edu.tatar.ru/files/a.XLS").unwrap().as_str(),
            "https://edu.tatar.ru/files/a.XLS"
        );
        assert!(excel_url("file:///tmp/a.xls").is_err());
    }

    fn app() -> nyagram::Dispatcher {
        let config: Config = serde_yaml::from_str(
            "nyagram:\n  bot-token: test\n  admin-id: 8\nspring:\n  datasource:\n    url: jdbc:mysql://localhost/test\n    username: test\n    password: test\n",
        ).unwrap();
        register_controllers(Nyagram::new(Bot::new("1:test").unwrap()))
            .state(config)
            .build()
            .unwrap()
    }

    fn message(user: i64, text: &str) -> Update {
        Update::new(1).message(
            Message::new(1, 1, Chat::new(7, "private".into()))
                .from(User::new(user, false, "Test".into()))
                .text(text),
        )
    }

    #[tokio::test]
    async fn valid_test_commands_reach_the_admin_handler() {
        let app = app();
        for command in [
            "/test parser https://edu.tatar.ru/files/14%20week.xls",
            "/test broadcast edu.tatar.ru/files/demo.xlsx",
            "/tb https://edu.tatar.ru/files/demo.xls",
            "/test clear",
        ] {
            assert!(
                matches!(app.dispatch(message(8, command)).await, Err(Error::MissingState(name))
                    if name == std::any::type_name::<Storage>()),
                "{command}",
            );
        }
        assert!(matches!(
            app.dispatch(message(8, "/test parser")).await,
            Err(Error::Argument(_))
        ));
    }

    #[tokio::test]
    async fn diagnostics_require_admin_before_processing_input() {
        let app = app();
        for command in [
            "/test",
            "/test dump example.com",
            "/test parser example.com",
            "/test broadcast example.com",
            "/test clear",
            "/tb example.com",
        ] {
            assert!(
                matches!(
                    app.dispatch(message(9, command)).await,
                    Err(Error::PermissionDenied(_))
                ),
                "{command}",
            );
        }
    }
}
