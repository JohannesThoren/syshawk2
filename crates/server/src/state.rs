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
    /// Host group whose members may log into the dashboard.
    pub required_group: String,
    /// The only browser origin allowed to talk to the dashboard API.
    pub allowed_origin: HeaderValue,
    pub login_limiter: std::sync::Arc<LoginLimiter>,
    pub trusted_proxies: Vec<IpAddr>,
    /// Current alarm settings; the alarm task reads them on every check.
    /// Latest network rate and process names per probe.
    pub live: std::sync::Arc<std::sync::RwLock<std::collections::HashMap<uuid::Uuid, crate::alerts::Live>>>,
    pub alert_settings: std::sync::Arc<std::sync::RwLock<AlertSettings>>,
    pub mail_configured: bool,
    pub webhook_configured: bool,
}

impl AppState {
    pub fn new(
        pool: PgPool,
        admin_token: String,
        required_group: String,
        allowed_origin: HeaderValue,
        trusted_proxies: Vec<IpAddr>,
    ) -> Self {
        let (tx, _rx) = broadcast::channel(1024);
        Self {
            pool,
            events: tx,
            admin_token,
            sessions: std::sync::Arc::new(SessionStore::new()),
            required_group,
            allowed_origin,
            login_limiter: Default::default(),
            trusted_proxies,
            live: Default::default(),
            alert_settings: Default::default(),
            mail_configured: false,
            webhook_configured: false,
        }
    }
}
