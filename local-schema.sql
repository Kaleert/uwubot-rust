CREATE TABLE IF NOT EXISTS students (
    user_id BIGINT NOT NULL PRIMARY KEY,
    chat_id BIGINT,
    first_name VARCHAR(255),
    selected_group VARCHAR(255),
    notifications_enabled BOOLEAN NOT NULL DEFAULT TRUE,
    show_codes BOOLEAN NOT NULL DEFAULT FALSE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS lessons (
    id BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
    group_name VARCHAR(255),
    day_of_week VARCHAR(16),
    lesson_number INT NOT NULL,
    raw_text VARCHAR(1000),
    teacher VARCHAR(1000),
    INDEX idx_group_day (group_name, day_of_week)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS parsing_meta (
    key_name VARCHAR(255) NOT NULL PRIMARY KEY,
    last_file_hash VARCHAR(255),
    last_file_url TEXT,
    last_date_range VARCHAR(255),
    week_start DATE,
    last_bell_schedule TEXT,
    last_check_time DATETIME(6),
    last_successful_update DATETIME(6)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS subject_aliases (
    id BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
    user_id BIGINT NOT NULL,
    original_name VARCHAR(255) NOT NULL,
    alias_name VARCHAR(255) NOT NULL,
    UNIQUE KEY uq_subject_aliases_user_original (user_id, original_name)
) ENGINE=InnoDB;
