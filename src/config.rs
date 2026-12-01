use anyhow::{Context, Result};
use serde::Deserialize;
use std::{fs, path::PathBuf};

#[derive(Clone, Debug, Deserialize)]
pub struct Config { pub nyagram: NyagramConfig, pub spring: SpringConfig, #[serde(default)] pub logging: Logging }
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct NyagramConfig {
    pub bot_token: String,
    #[serde(default)] pub bot_username: String,
    #[serde(default = "default_api_url")] pub api_url: String,
    pub admin_id: i64,
    #[serde(default = "default_mode")] pub mode: String,
    #[serde(default = "default_schedule_url")] pub schedule_url: String,
    #[serde(default)] pub scheduler: Scheduler,
}
fn default_mode() -> String { "POLLING".into() }
fn default_api_url() -> String { "https://api.telegram.org".into() }
fn default_schedule_url() -> String { "https://edu.tatar.ru/".into() }
#[derive(Clone, Debug, Deserialize)]
pub struct Scheduler { #[serde(default = "default_check_interval")] pub check_interval: u64 }
fn default_check_interval() -> u64 { 600_000 }
impl Default for Scheduler { fn default() -> Self { Self { check_interval: default_check_interval() } } }
#[derive(Clone, Debug, Deserialize)]
pub struct SpringConfig { pub datasource: Datasource }
#[derive(Clone, Debug, Deserialize)]
pub struct Datasource { pub url: String, pub username: String, pub password: String }
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Logging { #[serde(default)] pub level: std::collections::BTreeMap<String, String> }
impl Config {
    pub fn load() -> Result<Self> {
        let path = std::env::var_os("UWUBOT_CONFIG").map(PathBuf::from).unwrap_or_else(|| {
            std::env::current_exe().unwrap_or_else(|_| PathBuf::from("uwubot"))
                .parent().unwrap_or(std::path::Path::new(".")).join("config.yml")
        });
        let raw = fs::read_to_string(&path).with_context(|| format!("Cannot read {}", path.display()))?;
        let config: Self = serde_yaml::from_str(&raw).context("config.yml invalid")?;
        if !config.nyagram.mode.eq_ignore_ascii_case("POLLING") {
            anyhow::bail!("Only POLLING mode is implemented; got {}", config.nyagram.mode);
        }
        Ok(config)
    }
    pub fn database_url(&self) -> Result<String> {
        // Supports the existing JDBC style; credentials are encoded to preserve special symbols.
        let jdbc = self.spring.datasource.url.strip_prefix("jdbc:mysql://")
            .context("spring.datasource.url must begin with jdbc:mysql://")?;
        let mut url = url::Url::parse(&format!("mysql://{jdbc}"))?;
        url.set_username(&self.spring.datasource.username).map_err(|_| anyhow::anyhow!("invalid DB user"))?;
        url.set_password(Some(&self.spring.datasource.password)).map_err(|_| anyhow::anyhow!("invalid DB password"))?;
        // MySQL JDBC parameters are NOT sqlx options.
        url.set_query(None);
        Ok(url.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn old_yaml_shape_is_accepted() {
        let yaml = r#"nyagram:
  bot-token: test
  admin-id: 1
  scheduler:
    check-interval: 600000
spring:
  datasource:
    url: jdbc:mysql://localhost:3306/uwubot?useSSL=false
    username: root
    password: 'special@pass'
"#;
        let config: Config = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(config.nyagram.scheduler.check_interval, 600000);
        assert_eq!(config.nyagram.api_url, "https://api.telegram.org");
        assert!(config.database_url().unwrap().contains("special%40pass"));
    }
}
