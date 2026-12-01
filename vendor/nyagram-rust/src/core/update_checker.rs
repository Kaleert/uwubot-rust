use semver::Version;
use serde::Deserialize;
use std::{error::Error, sync::Once, time::Duration};

/// Содержимое package.json, встроенное в библиотеку при компиляции.
const PACKAGE: &str = include_str!("../../package.json");
/// Максимальный объём загружаемых метаданных релиза в байтах.
const MAX_MANIFEST_BYTES: usize = 32 * 1024;
/// Гарантирует запуск фоновой проверки один раз за процесс.
static STARTED: Once = Once::new();

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
/// Метаданные текущей сборки, читаемые из встроенного package.json.
struct LocalManifest {
    /// Имя пакета для HTTP User-Agent и проверки метаданных релиза.
    name: String,
    /// Версия Telegram Bot API, поддерживаемая сборкой.
    telegram_api_version: String,
    /// Адрес репозитория, из которого формируется ссылка на релизы.
    repository: String,
    /// Адрес JSON с метаданными опубликованного релиза.
    update_manifest_url: String,
}

#[derive(Deserialize)]
/// Метаданные релиза, полученные по HTTP.
struct ReleaseManifest {
    /// Имя пакета, которому принадлежит релиз.
    name: String,
    /// Опубликованная версия в формате SemVer.
    version: String,
}

/// Запускает фоновую проверку релиза при первом вызове в процессе.
pub(crate) fn start() {
    STARTED.call_once(|| {
        tokio::spawn(async {
            if let Err(error) = check().await {
                tracing::debug!(%error, "could not check for Nyagram releases");
            }
        });
    });
}

/// Загружает сведения о релизе и пишет предупреждение, если опубликована более новая версия.
///
/// # Возвращаемое значение
///
/// Значение `Ok(())`, если сведения о релизе получены и версия проверена.
async fn check() -> Result<(), Box<dyn Error + Send + Sync>> {
    let local: LocalManifest = serde_json::from_str(PACKAGE)?;
    let version = Version::parse(env!("CARGO_PKG_VERSION"))?;
    tracing::info!(
        %version,
        telegram_api = %local.telegram_api_version,
        "Nyagram framework started",
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .user_agent(format!("{}/{version}", local.name))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let manifest = fetch_manifest(&client, &local.update_manifest_url).await?;
    if let Some(latest) = newer_release(&version, &local.name, manifest)? {
        let releases = format!("{}/releases", local.repository.trim_end_matches('/'));
        tracing::warn!(current = %version, latest = %latest, %releases, "Nyagram update available");
    }
    Ok(())
}

/// Читает JSON метаданных релиза, соблюдая ограничение на размер ответа.
///
/// # Параметры
///
/// - `client` — HTTP-клиент, используемый для отправки запроса.
/// - `url` — адрес JSON с метаданными релиза.
///
/// # Возвращаемое значение
///
/// Метаданные релиза, десериализованные из HTTP-ответа.
async fn fetch_manifest(
    client: &reqwest::Client,
    url: &str,
) -> Result<ReleaseManifest, Box<dyn Error + Send + Sync>> {
    let mut response = client.get(url).send().await?.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > MAX_MANIFEST_BYTES - bytes.len() {
            return Err("Nyagram release manifest is too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&bytes)?)
}

/// Сверяет имя пакета и возвращает версию релиза, если она новее текущей по SemVer.
///
/// # Параметры
///
/// - `current` — версия текущей сборки.
/// - `name` — ожидаемое имя пакета.
/// - `manifest` — полученные метаданные опубликованного релиза.
///
/// # Возвращаемое значение
///
/// Более новая версия пакета либо `None`, если опубликованная версия не новее текущей.
fn newer_release(
    current: &Version,
    name: &str,
    manifest: ReleaseManifest,
) -> Result<Option<Version>, Box<dyn Error + Send + Sync>> {
    if name != manifest.name {
        return Err("unexpected package in Nyagram release manifest".into());
    }
    let remote = Version::parse(&manifest.version)?;
    Ok(remote.cmp_precedence(current).is_gt().then_some(remote))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[test]
    fn package_metadata_matches_cargo_and_the_api_schema() {
        let manifest: ReleaseManifest = serde_json::from_str(PACKAGE).unwrap();
        let local: LocalManifest = serde_json::from_str(PACKAGE).unwrap();
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../schema/bot-api-10.4.json")).unwrap();
        assert_eq!(manifest.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(schema["version"], local.telegram_api_version);
        assert_eq!(local.repository, env!("CARGO_PKG_REPOSITORY"));
    }

    #[test]
    fn compares_versions_by_semver_and_checks_the_package_name() {
        let current = Version::parse("1.2.9").unwrap();
        let manifest = |name: &str, version: &str| ReleaseManifest {
            name: name.into(),
            version: version.into(),
        };
        for (version, newer) in [
            ("1.2.10", true),
            ("1.2.9+build", false),
            ("1.2.9-rc.1", false),
        ] {
            assert_eq!(
                newer_release(&current, "nyagram-rust", manifest("nyagram-rust", version))
                    .unwrap()
                    .is_some(),
                newer
            );
        }
        assert!(newer_release(&current, "nyagram-rust", manifest("nyagram", "2.0.0")).is_err());
        assert!(newer_release(
            &current,
            "nyagram-rust",
            manifest("nyagram-rust", "unknown")
        )
        .is_err());
    }

    #[tokio::test]
    async fn reads_a_release_manifest_without_bot_credentials() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/package.json", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 256];
            while !request.ends_with(b"\r\n\r\n") {
                let size = stream.read(&mut chunk).await.unwrap();
                assert_ne!(size, 0);
                request.extend_from_slice(&chunk[..size]);
            }
            let request = String::from_utf8(request).unwrap();
            assert!(request.starts_with("GET /package.json "));
            assert!(!request.to_ascii_lowercase().contains("authorization:"));
            let body = r#"{"name":"nyagram-rust","version":"1.0.0"}"#;
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).await.unwrap();
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let manifest = fetch_manifest(&client, &url).await.unwrap();
        let current = Version::parse("0.1.0").unwrap();
        assert_eq!(
            newer_release(&current, "nyagram-rust", manifest).unwrap(),
            Some(Version::parse("1.0.0").unwrap())
        );
        server.await.unwrap();
    }
}
