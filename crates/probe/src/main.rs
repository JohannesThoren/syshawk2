mod collector;
mod config;
mod services;

use collector::Collector;
use config::ProbeConfig;
use shawk_common::IngestRequest;
use std::time::Duration;
use tracing::{error, info, warn};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let config_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "probe".to_string());
    let cfg = ProbeConfig::load(&config_path)?;
    info!(webhook = %cfg.webhook_url, interval = cfg.interval_secs, "shawk-probe starting");

    run_metrics_loop(cfg).await
}

async fn run_metrics_loop(cfg: ProbeConfig) -> anyhow::Result<()> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()?;

    let mut collector = Collector::new(cfg.top_processes);
    let mut interval = tokio::time::interval(Duration::from_secs(cfg.interval_secs));

    loop {
        interval.tick().await;
        let mut snapshot = collector.collect();
        snapshot.services = services::list().await;
        let body = IngestRequest { snapshot };

        match client
            .post(&cfg.webhook_url)
            .bearer_auth(&cfg.webhook_key)
            .json(&body)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                info!("snapshot sent");
            }
            Ok(resp) => {
                warn!(status = %resp.status(), "server rejected snapshot");
            }
            Err(e) => {
                error!(error = %e, "failed to reach server");
            }
        }
    }
}
