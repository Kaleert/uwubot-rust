use crate::schedule::Lesson;
use anyhow::Result;
use sqlx::{MySqlPool, Row};
use std::{collections::{HashMap, HashSet}, sync::Arc};

#[derive(Clone)]
pub struct Storage(pub MySqlPool, Arc<HashMap<String, String>>);

impl Storage {
    /// Resolve Hibernate's camelCase or snake_case physical naming without altering the DB.
    pub fn column<'a>(&'a self, table: &str, logical: &'a str) -> &'a str {
        self.1.get(&format!("{table}.{logical}"))
            .map(String::as_str).unwrap_or(logical)
    }
    pub fn sql(&self, statement: &str) -> String {
        let table = ["lessons", "students", "parsing_meta", "subject_aliases"]
            .into_iter().find(|name| statement.contains(name)).unwrap_or("");
        let re = regex::Regex::new(r"\b[a-z][a-z0-9_]*\b").expect("valid identifier regex");
        re.replace_all(statement, |cap: &regex::Captures<'_>| {
            let key = cap.get(0).unwrap().as_str();
            self.1.get(&format!("{table}.{key}"))
                .map_or_else(|| key.to_string(), |actual| format!("`{actual}`"))
        }).into_owned()
    }
}


impl Storage {
    pub async fn connect(url: &str) -> Result<Self> {
        let pool = MySqlPool::connect(url).await?;
        let rows = sqlx::query("SELECT TABLE_NAME, COLUMN_NAME FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME IN ('lessons','students','parsing_meta','subject_aliases')")
            .fetch_all(&pool).await?;
        let known: HashSet<(String, String)> = rows.into_iter()
            .map(|row| (row.get("TABLE_NAME"),row.get("COLUMN_NAME"))).collect();
        let mut mapping: HashMap<String, String> = HashMap::new();
        for (table, snake, camel) in [
            ("students","user_id","userId"),("students","chat_id","chatId"),
            ("students","selected_group","selectedGroup"),
            ("students","notifications_enabled","notificationsEnabled"),
            ("students","show_codes","showCodes"),
            ("lessons","lesson_number","lessonNumber"),("lessons","raw_text","rawText"),
            ("parsing_meta","key_name","keyName"),
            ("parsing_meta","last_file_hash","lastFileHash"),
            ("parsing_meta","last_file_url","lastFileUrl"),
            ("parsing_meta","last_date_range","lastDateRange"),
            ("parsing_meta","last_bell_schedule","lastBellSchedule"),
            ("parsing_meta","last_check_time","lastCheckTime"),
            ("parsing_meta","last_successful_update","lastSuccessfulUpdate"),
            ("parsing_meta","week_start","weekStart")
        ] {
            if !known.contains(&(table.to_string(), snake.to_string()))
                && known.contains(&(table.to_string(), camel.to_string())) {
                mapping.insert(format!("{table}.{snake}"), camel.to_string());
            }
        }
        Ok(Self(pool, Arc::new(mapping)))
    }
    pub async fn lessons(&self) -> Result<Vec<Lesson>> {
        let rows = sqlx::query(&self.sql("SELECT group_name, day_of_week, lesson_number, raw_text, teacher FROM lessons"))
            .fetch_all(&self.0).await?;
        Ok(rows.iter().map(|r| Lesson {
            group: r.get("group_name"),
            day: match r.get::<String, _>("day_of_week").as_str() {
                "MONDAY" => 1, "TUESDAY" => 2, "WEDNESDAY" => 3,
                "THURSDAY" => 4, "FRIDAY" => 5, "SATURDAY" => 6, _ => 7,
            },
            number: r.get(self.column("lessons", "lesson_number")),
            subject: r.try_get::<Option<String>, _>(self.column("lessons", "raw_text")).ok().flatten().unwrap_or_default(),
            teacher: r.try_get::<Option<String>, _>("teacher").ok().flatten().unwrap_or_default(),
        }).collect())
    }
    pub async fn group_for(&self, user: i64) -> Result<Option<String>> {
        Ok(sqlx::query_scalar::<_, Option<String>>(&self.sql("SELECT selected_group FROM students WHERE user_id = ?"))
            .bind(user).fetch_optional(&self.0).await?.flatten())
    }
    pub async fn register(&self, user: i64, chat: i64) -> Result<()> {
        sqlx::query(&self.sql("INSERT INTO students (user_id, chat_id, notifications_enabled, show_codes) VALUES (?, ?, 1, 0) ON DUPLICATE KEY UPDATE chat_id=VALUES(chat_id)"))
            .bind(user).bind(chat).execute(&self.0).await?;
        Ok(())
    }
    pub async fn set_group(&self, user: i64, chat: i64, group: &str) -> Result<()> {
        self.register(user, chat).await?;
        sqlx::query(&self.sql("UPDATE students SET selected_group=? WHERE user_id=?")).bind(group).bind(user).execute(&self.0).await?;
        Ok(())
    }
    pub async fn update(&self, lessons: &[Lesson], hash: &str, file_url: &str, bell: &str, date_range: &str, week_start: Option<chrono::NaiveDate>) -> Result<()> {
        let mut tx = self.0.begin().await?;
        sqlx::query(&self.sql("DELETE FROM lessons")).execute(&mut *tx).await?;
        for lesson in lessons {
            let day = ["", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY", "SUNDAY"][lesson.day as usize];
            sqlx::query(&self.sql("INSERT INTO lessons (group_name, day_of_week, lesson_number, raw_text, teacher) VALUES (?,?,?,?,?)"))
                .bind(&lesson.group).bind(day).bind(lesson.number).bind(&lesson.subject).bind(&lesson.teacher)
                .execute(&mut *tx).await?;
        }
        sqlx::query(&self.sql("INSERT INTO parsing_meta (key_name, last_file_hash, last_file_url, last_date_range, last_bell_schedule, week_start, last_successful_update, last_check_time) VALUES ('schedule_file', ?, ?, ?, ?, ?, NOW(), NOW()) ON DUPLICATE KEY UPDATE last_file_hash=VALUES(last_file_hash), last_file_url=VALUES(last_file_url), last_date_range=VALUES(last_date_range), last_bell_schedule=VALUES(last_bell_schedule), week_start=VALUES(week_start), last_successful_update=NOW(), last_check_time=NOW()"))
            .bind(hash).bind(file_url).bind(date_range).bind(bell).bind(week_start.map(|d| d.format("%Y-%m-%d").to_string())).execute(&mut *tx).await?;
        if let Some(date) = week_start {
            sqlx::query("INSERT INTO uwubot_menu_weeks (week_start,bells,lessons) VALUES (?,?,?) ON DUPLICATE KEY UPDATE bells=VALUES(bells),lessons=VALUES(lessons)")
                .bind(crate::menu::week_of(date).to_string()).bind(bell).bind(serde_json::to_string(lessons)?)
                .execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn record_schedule_check(&self) -> Result<()> {
        sqlx::query(&self.sql("INSERT INTO parsing_meta (key_name, last_check_time) VALUES ('schedule_file', NOW()) ON DUPLICATE KEY UPDATE last_check_time=NOW()"))
            .execute(&self.0).await?;
        Ok(())
    }
    pub async fn last_hash(&self) -> Result<Option<String>> {
        Ok(sqlx::query_scalar::<_, Option<String>>(&self.sql("SELECT last_file_hash FROM parsing_meta WHERE key_name='schedule_file'"))
            .fetch_optional(&self.0).await?.flatten())
    }
}

#[derive(Debug, Clone)]
pub struct StudentSettings {
    pub notifications: bool,
    pub show_codes: bool,
}
impl Storage {
    pub async fn settings(&self, user: i64) -> Result<Option<StudentSettings>> {
        let row = sqlx::query(&self.sql("SELECT notifications_enabled, show_codes FROM students WHERE user_id=?"))
            .bind(user).fetch_optional(&self.0).await?;
        Ok(row.map(|r| StudentSettings {
            notifications: r.try_get::<bool, _>(self.column("students", "notifications_enabled")).unwrap_or(true),
            show_codes: r.try_get::<bool, _>(self.column("students", "show_codes")).unwrap_or(false),
        }))
    }
    pub async fn toggle(&self, user: i64, field: &str) -> Result<()> {
        let query = match field {
            "notifications" => "UPDATE students SET notifications_enabled=NOT notifications_enabled WHERE user_id=?",
            "codes" => "UPDATE students SET show_codes=NOT show_codes WHERE user_id=?",
            _ => anyhow::bail!("Unknown setting"),
        };
        sqlx::query(&self.sql(query)).bind(user).execute(&self.0).await?;
        Ok(())
    }
    pub async fn aliases(&self, user: i64) -> Result<Vec<(i64, String, String)>> {
        let rows = sqlx::query(&self.sql("SELECT id, original_name, alias_name FROM subject_aliases WHERE user_id=? ORDER BY original_name"))
            .bind(user).fetch_all(&self.0).await?;
        Ok(rows.into_iter().map(|r| (r.get("id"),r.get("original_name"),r.get("alias_name"))).collect())
    }
    pub async fn set_alias(&self, user: i64, original: &str, alias: &str) -> Result<()> {
        sqlx::query(&self.sql("INSERT INTO subject_aliases (user_id, original_name, alias_name) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE alias_name=VALUES(alias_name)"))
            .bind(user).bind(original).bind(alias).execute(&self.0).await?;
        Ok(())
    }
    pub async fn delete_alias(&self, user: i64, original: &str) -> Result<()> {
        sqlx::query(&self.sql("DELETE FROM subject_aliases WHERE user_id=? AND LOWER(original_name)=LOWER(?)"))
            .bind(user).bind(original).execute(&self.0).await?;
        Ok(())
    }
    pub async fn delete_alias_by_id(&self, user: i64, id: i64) -> Result<()> {
        sqlx::query(&self.sql("DELETE FROM subject_aliases WHERE user_id=? AND id=?"))
            .bind(user).bind(id).execute(&self.0).await?;
        Ok(())
    }
    pub async fn chat_targets(&self, filter: &str) -> Result<Vec<i64>> {
        let condition = match filter {
            "HAS_GROUP" => "selected_group IS NOT NULL",
            "NO_GROUP" => "selected_group IS NULL",
            "NOTIFICATIONS_ON" => "notifications_enabled=1",
            _ => "1=1",
        };
        let sql = format!("SELECT DISTINCT chat_id FROM students WHERE chat_id IS NOT NULL AND {condition}");
        Ok(sqlx::query_scalar::<_, i64>(&sql).fetch_all(&self.0).await?)
    }
    pub async fn stats(&self) -> Result<(i64, i64, Option<String>, Option<String>)> {
        let users = sqlx::query_scalar::<_, i64>(&self.sql("SELECT COUNT(*) FROM students")).fetch_one(&self.0).await?;
        let lessons = sqlx::query_scalar::<_, i64>(&self.sql("SELECT COUNT(*) FROM lessons")).fetch_one(&self.0).await?;
        let row = sqlx::query(&self.sql("SELECT DATE_FORMAT(last_check_time, '%d.%m %H:%i') AS checked, DATE_FORMAT(last_successful_update, '%d.%m %H:%i') AS updated FROM parsing_meta WHERE key_name='schedule_file'"))
            .fetch_optional(&self.0).await?;
        let (checked, updated) = row.map(|r| (r.try_get("checked").ok(), r.try_get("updated").ok())).unwrap_or((None, None));
        Ok((users,lessons,checked,updated))
    }
    pub async fn week_start(&self) -> Result<Option<chrono::NaiveDate>> {
        // sqlx `chrono` optional mapping avoided: read a stable SQL DATE_FORMAT string.
        let s = sqlx::query_scalar::<_, Option<String>>(&self.sql("SELECT DATE_FORMAT(week_start, '%Y-%m-%d') FROM parsing_meta WHERE key_name='schedule_file'"))
            .fetch_optional(&self.0).await?.flatten();
        Ok(s.and_then(|s| chrono::NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok()))
    }
}
impl Storage {
    pub async fn subscribed_chats(&self, group: &str) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar::<_, i64>(&self.sql("SELECT DISTINCT chat_id FROM students WHERE selected_group=? AND notifications_enabled=1 AND chat_id IS NOT NULL"))
            .bind(group).fetch_all(&self.0).await?)
    }
    pub async fn all_notification_chats(&self) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar::<_, i64>(&self.sql("SELECT DISTINCT chat_id FROM students WHERE notifications_enabled=1 AND chat_id IS NOT NULL"))
            .fetch_all(&self.0).await?)
    }
    pub async fn previous_bells(&self) -> Result<Option<String>> {
        Ok(sqlx::query_scalar::<_, Option<String>>(&self.sql("SELECT last_bell_schedule FROM parsing_meta WHERE key_name='schedule_file'"))
            .fetch_optional(&self.0).await?.flatten())
    }
    pub async fn clear_lessons(&self) -> Result<u64> {
        let mut tx = self.0.begin().await?;
        let week: Option<String> = sqlx::query_scalar(&self.sql(
            "SELECT DATE_FORMAT(week_start,'%Y-%m-%d') FROM parsing_meta WHERE key_name='schedule_file' FOR UPDATE"
        )).fetch_optional(&mut *tx).await?.flatten();
        let count = sqlx::query("DELETE FROM lessons")
            .execute(&mut *tx).await?.rows_affected();
        if let Some(week) = week {
            let date = chrono::NaiveDate::parse_from_str(&week, "%Y-%m-%d")?;
            sqlx::query("DELETE FROM uwubot_menu_weeks WHERE week_start=?")
                .bind(crate::menu::week_of(date).to_string()).execute(&mut *tx).await?;
        }
        sqlx::query(&self.sql(
            "UPDATE parsing_meta SET last_file_hash=NULL, last_bell_schedule=NULL, week_start=NULL WHERE key_name='schedule_file'"
        )).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(count)
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MenuPreferences {
    pub compact: bool,
    pub reminder_minutes: Vec<u32>,
    pub groups: Vec<Favorite>,
    pub teachers: Vec<Favorite>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Favorite {
    pub name: String,
    pub muted: bool,
}

pub struct Week {
    pub date: chrono::NaiveDate,
    pub bells: String,
    pub lessons: Vec<Lesson>,
}
impl Storage {
    pub async fn menu_schema(&self) -> Result<()> {
        sqlx::query("SELECT 1 FROM uwubot_menu_preferences LIMIT 1").execute(&self.0).await?;
        sqlx::query("SELECT 1 FROM uwubot_menu_weeks LIMIT 1").execute(&self.0).await?;
        sqlx::query("SELECT 1 FROM uwubot_menu_reminders LIMIT 1").execute(&self.0).await?;
        Ok(())
    }

    pub async fn menu_preferences(&self, user: i64) -> Result<MenuPreferences> {
        let raw: Option<String> = sqlx::query_scalar("SELECT preferences FROM uwubot_menu_preferences WHERE user_id=?")
            .bind(user).fetch_optional(&self.0).await?;
        raw.as_deref().map(serde_json::from_str).transpose().map(|v| v.unwrap_or_default()).map_err(Into::into)
    }

    pub async fn edit_menu_preferences<R>(&self, user: i64, chat: i64, edit: impl FnOnce(&mut MenuPreferences) -> R) -> Result<R> {
        let mut tx = self.0.begin().await?;
        sqlx::query("INSERT IGNORE INTO uwubot_menu_preferences (user_id,chat_id,preferences) VALUES (?,?,'{}')")
            .bind(user).bind(chat).execute(&mut *tx).await?;
        let raw: String = sqlx::query_scalar("SELECT preferences FROM uwubot_menu_preferences WHERE user_id=? FOR UPDATE")
            .bind(user).fetch_one(&mut *tx).await?;
        let mut prefs = serde_json::from_str(&raw)?;
        let result = edit(&mut prefs);
        sqlx::query("UPDATE uwubot_menu_preferences SET preferences=?,chat_id=? WHERE user_id=?")
            .bind(serde_json::to_string(&prefs)?).bind(chat).bind(user).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(result)
    }

    pub async fn remember_week(&self, week: &Week, overwrite: bool) -> Result<()> {
        let sql = if overwrite {
            "INSERT INTO uwubot_menu_weeks (week_start,bells,lessons) VALUES (?,?,?) ON DUPLICATE KEY UPDATE bells=VALUES(bells),lessons=VALUES(lessons)"
        } else {
            "INSERT IGNORE INTO uwubot_menu_weeks (week_start,bells,lessons) VALUES (?,?,?)"
        };
        sqlx::query(sql).bind(week.date.to_string()).bind(&week.bells).bind(serde_json::to_string(&week.lessons)?)
            .execute(&self.0).await?;
        Ok(())
    }

    pub async fn archive_dates(&self) -> Result<Vec<chrono::NaiveDate>> {
        let rows: Vec<String> = sqlx::query_scalar("SELECT DATE_FORMAT(week_start,'%Y-%m-%d') FROM uwubot_menu_weeks ORDER BY week_start DESC")
            .fetch_all(&self.0).await?;
        rows.into_iter().map(|s| chrono::NaiveDate::parse_from_str(&s, "%Y-%m-%d").map_err(Into::into)).collect()
    }

    pub async fn menu_week(&self, date: chrono::NaiveDate) -> Result<Option<Week>> {
        let row: Option<(String, String)> = sqlx::query_as("SELECT bells,lessons FROM uwubot_menu_weeks WHERE week_start=?")
            .bind(date.to_string()).fetch_optional(&self.0).await?;
        row.map(|(bells, raw)| Ok(Week { date, bells, lessons: serde_json::from_str(&raw)? })).transpose()
    }

    pub async fn menu_subscribers(&self) -> Result<Vec<(i64, i64, MenuPreferences)>> {
        let rows: Vec<(i64, i64, String)> = sqlx::query_as("SELECT user_id,chat_id,preferences FROM uwubot_menu_preferences")
            .fetch_all(&self.0).await?;
        rows.into_iter().map(|(user, chat, raw)| Ok((user, chat, serde_json::from_str(&raw)?))).collect()
    }

    pub async fn claim_reminder(&self, user: i64, date: chrono::NaiveDate, key: &str) -> Result<bool> {
        Ok(sqlx::query("INSERT IGNORE INTO uwubot_menu_reminders (user_id,lesson_date,reminder_key) VALUES (?,?,?)")
            .bind(user).bind(date.to_string()).bind(key).execute(&self.0).await?.rows_affected() != 0)
    }

    pub async fn release_reminder(&self, user: i64, date: chrono::NaiveDate, key: &str) -> Result<()> {
        sqlx::query("DELETE FROM uwubot_menu_reminders WHERE user_id=? AND lesson_date=? AND reminder_key=?")
            .bind(user).bind(date.to_string()).bind(key).execute(&self.0).await?;
        Ok(())
    }
}

impl Storage {
    pub async fn notification_targets(&self) -> Result<Vec<(i64, i64, Option<String>)>> {
        Ok(sqlx::query_as(&self.sql("SELECT user_id,chat_id,selected_group FROM students WHERE notifications_enabled=1 AND chat_id IS NOT NULL"))
            .fetch_all(&self.0).await?)
    }
}
