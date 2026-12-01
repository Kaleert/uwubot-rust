CREATE TABLE IF NOT EXISTS uwubot_menu_preferences (
    user_id BIGINT PRIMARY KEY,
    chat_id BIGINT NOT NULL,
    preferences TEXT NOT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS uwubot_menu_weeks (
    week_start DATE PRIMARY KEY,
    bells TEXT NOT NULL,
    lessons MEDIUMTEXT NOT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS uwubot_menu_reminders (
    user_id BIGINT NOT NULL,
    lesson_date DATE NOT NULL,
    reminder_key CHAR(32) NOT NULL,
    PRIMARY KEY (user_id, lesson_date, reminder_key)
) ENGINE=InnoDB;
