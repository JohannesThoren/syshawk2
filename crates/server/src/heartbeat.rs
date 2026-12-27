//! Tells an outside service that this server is alive, so that someone notices
//! when it is not.

use crate::state::AppState;
use std::{sync::Arc, time::Duration};

pub fn url(value: Option<String>) -> anyhow::Result<Option<reqwest::Url>> {
    let Some(value) = value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let url: reqwest::Url = value.parse().map_err(|_| anyhow::anyhow!("HEARTBEAT_URL is not a URL"))?;
    anyhow::ensure!(matches!(url.scheme(), "http" | "https"), "HEARTBEAT_URL must be http(s)");
    Ok(Some(url))
}

pub async fn run(state: Arc<AppState>, url: reqwest::Url) {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("static client settings");
    let mut interval = tokio::time::interval(Duration::from_secs(60));
    loop {
        interval.tick().await;
        // Without the database nothing is monitored, so stay silent.
        if let Err(e) = sqlx::query("SELECT 1").execute(&state.pool).await {
            tracing::error!(error = %e, "no heartbeat: database unreachable");
            continue;
        }
        // The address is a secret of its own, so it stays out of the log.
        match http.get(url.clone()).send().await {
            Ok(res) if res.status().is_success() => {}
            Ok(res) => tracing::warn!(status = %res.status(), "heartbeat refused"),
            Err(e) => tracing::warn!(error = %e.without_url(), "heartbeat failed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses() {
        assert!(url(None).unwrap().is_none());
        assert!(url(Some("  ".into())).unwrap().is_none());
        assert!(url(Some("https://hc.example/ping/abc".into())).unwrap().is_some());
        assert!(url(Some("ftp://x".into())).is_err());
    }
}
