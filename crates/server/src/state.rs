use crate::session::SessionStore;
use shawk_common::WsEvent;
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
}

impl AppState {
    pub fn new(pool: PgPool, admin_token: String, required_group: String) -> Self {
        let (tx, _rx) = broadcast::channel(1024);
        Self {
            pool,
            events: tx,
            admin_token,
            sessions: std::sync::Arc::new(SessionStore::new()),
            required_group,
        }
    }
}
