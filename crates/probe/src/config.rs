use serde::Deserialize;

/// Where to send, and how often. The address and key normally come from
/// SHAWK_WEBHOOK_URL and SHAWK_WEBHOOK_KEY; older installs have
/// `server_url` and `token` in probe.toml instead.
#[derive(Debug, Clone)]
pub struct ProbeConfig {
    /// Full address each snapshot is POSTed to.
    pub webhook_url: String,
    /// Sent as a bearer token.
    pub webhook_key: String,
    /// Seconds between snapshots.
    pub interval_secs: u64,
    /// How many top processes (by CPU) to include per snapshot.
    pub top_processes: usize,
}

#[derive(Debug, Default, Deserialize)]
struct FileConfig {
    server_url: Option<String>,
    token: Option<String>,
    #[serde(default = "default_interval")]
    interval_secs: u64,
    #[serde(default = "default_top_n")]
    top_processes: usize,
}

fn default_interval() -> u64 {
    5
}

fn default_top_n() -> usize {
    15
}

impl ProbeConfig {
    pub fn load(path: &str) -> anyhow::Result<Self> {
        let file = config::Config::builder()
            .add_source(config::File::with_name(path).required(false))
            .add_source(config::Environment::with_prefix("SHAWK_PROBE"))
            .build()?
            .try_deserialize()?;
        let var = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
        resolve(file, var("SHAWK_WEBHOOK_URL"), var("SHAWK_WEBHOOK_KEY"))
    }
}

/// The environment wins over the file. The two variables belong together: a
/// new address must never be sent a key that was meant for another server.
fn resolve(
    file: FileConfig,
    url: Option<String>,
    key: Option<String>,
) -> anyhow::Result<ProbeConfig> {
    let (webhook_url, webhook_key) = match (url, key) {
        (Some(url), Some(key)) => (url, key),
        (None, None) => match (file.server_url, file.token) {
            (Some(base), Some(token)) => {
                (format!("{}/api/ingest", base.trim_end_matches('/')), token)
            }
            _ => anyhow::bail!("set SHAWK_WEBHOOK_URL and SHAWK_WEBHOOK_KEY"),
        },
        _ => anyhow::bail!("SHAWK_WEBHOOK_URL and SHAWK_WEBHOOK_KEY must both be set"),
    };
    Ok(ProbeConfig {
        webhook_url,
        webhook_key,
        interval_secs: file.interval_secs,
        top_processes: file.top_processes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn old_file() -> FileConfig {
        FileConfig {
            server_url: Some("https://old.example/".into()),
            token: Some("old-token".into()),
            interval_secs: 5,
            top_processes: 15,
        }
    }

    fn some(s: &str) -> Option<String> {
        Some(s.to_string())
    }

    #[test]
    fn environment_wins_and_is_used_as_is() {
        let cfg = resolve(
            old_file(),
            some("https://new.example/api/ingest"),
            some("k"),
        )
        .unwrap();
        assert_eq!(cfg.webhook_url, "https://new.example/api/ingest");
        assert_eq!(cfg.webhook_key, "k");
    }

    #[test]
    fn old_config_file_still_works() {
        let cfg = resolve(old_file(), None, None).unwrap();
        assert_eq!(cfg.webhook_url, "https://old.example/api/ingest");
        assert_eq!(cfg.webhook_key, "old-token");
    }

    #[test]
    fn half_an_environment_never_borrows_the_files_key() {
        assert!(resolve(old_file(), some("https://new.example/x"), None).is_err());
        assert!(resolve(old_file(), None, some("k")).is_err());
    }

    #[test]
    fn nothing_configured_is_an_error() {
        assert!(resolve(FileConfig::default(), None, None).is_err());
    }
}
