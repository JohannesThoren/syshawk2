use crate::{db, state::AppState};
use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, MethodRouter},
    Json,
};
use shawk_common::{AlertConfig, AlertLimits};
use std::sync::Arc;

/// Mounted behind the session check.
pub fn route() -> MethodRouter<Arc<AppState>> {
    get(read).put(write)
}

async fn read(State(state): State<Arc<AppState>>) -> Json<AlertConfig> {
    let limits = *state.alert_limits.read().unwrap();
    Json(AlertConfig { limits, mail_enabled: state.mail_enabled })
}

async fn write(
    State(state): State<Arc<AppState>>,
    Json(limits): Json<AlertLimits>,
) -> Result<StatusCode, StatusCode> {
    if !limits.is_valid() {
        return Err(StatusCode::BAD_REQUEST);
    }
    db::save_alert_limits(&state.pool, &limits).await.map_err(|e| {
        tracing::error!(error = %e, "database error");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    *state.alert_limits.write().unwrap() = limits;
    tracing::info!(?limits, "alarm limits changed");
    Ok(StatusCode::NO_CONTENT)
}
