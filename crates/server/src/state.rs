use crate::{login_limit::LoginLimiter, session::SessionStore};
use axum::http::HeaderValue;
use std::net::IpAddr;
use shawk_common::{AlertSettings, WsEvent};
use sqlx::PgPool;
use tokio::sync::broadcast;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub events: broadcast::Sender<WsEvent>,
    /// Simple shared-secret admin auth for probe registration. Set via ADMIN_TOKEN env var.
    pub admin_token: String,
    pub sessions: std::sync::Arc<SessionStore>,
    /// The only browser origin allowed to talk to the dashboard API.
    pub allowed_origin: HeaderValue,
    pub login_limiter: std::sync::Arc<LoginLimiter>,
    pub trusted_proxies: Vec<IpAddr>,
    /// Current alarm settings; the alarm task reads them on every check.
    /// Latest network rate and process names per probe.
    pub live: std::sync::Arc<std::sync::RwLock<std::collections::HashMap<uuid::Uuid, crate::alerts::Live>>>,
    pub alert_settings: std::sync::Arc<std::sync::RwLock<AlertSettings>>,
    /// The latest outcome of each check.
    pub check_results: std::sync::Arc<std::sync::RwLock<std::collections::HashMap<uuid::Uuid, crate::checks::CheckResult>>>,
    pub mail_configured: bool,
    pub webhook_configured: bool,
    /// The configured channels, for the test button.
    pub channels: (Option<crate::alerts::Mailer>, Option<crate::alerts::Webhook>),
    pub timezone: chrono_tz::Tz,
    pub alarms: std::sync::Arc<std::sync::RwLock<crate::alerts::Alarms>>,
}

impl AppState {
    pub fn new(
        pool: PgPool,
        admin_token: String,
        allowed_origin: HeaderValue,
        trusted_proxies: Vec<IpAddr>,
    ) -> Self {
        let (tx, _rx) = broadcast::channel(1024);
        Self {
            pool,
            events: tx,
            admin_token,
            sessions: std::sync::Arc::new(SessionStore::new()),
            allowed_origin,
            login_limiter: Default::default(),
            trusted_proxies,
            live: Default::default(),
            alert_settings: Default::default(),
            check_results: Default::default(),
            mail_configured: false,
            webhook_configured: false,
            channels: (None, None),
            timezone: chrono_tz::UTC,
            alarms: Default::default(),
        }
    }
}

impl AppState {
    /// The signed-in user, unless the account was removed or got a new password.
    pub async fn session_user(&self, token: &str) -> Option<String> {
        let session = self.sessions.get(token)?;
        match crate::users::password_hash_of(&self.pool, &session.username).await {
            Ok(Some(hash)) if hash == session.stamp => Some(session.username),
            Ok(_) => {
                self.sessions.revoke(token);
                None
            }
            Err(e) => {
                tracing::error!(error = %e, "database error");
                None
            }
        }
    }
}
