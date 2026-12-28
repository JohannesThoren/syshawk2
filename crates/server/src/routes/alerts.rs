use crate::{db, state::AppState};
use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, MethodRouter},
    Json,
};
use shawk_common::{AlertConfig, AlertSettings};
use std::sync::Arc;

/// Mounted behind the session check.
pub fn route() -> MethodRouter<Arc<AppState>> {
    get(read).put(write)
}

#[derive(serde::Serialize)]
struct TextInfo {
    key: &'static str,
    label: &'static str,
    default: &'static str,
}

#[derive(serde::Serialize)]
struct View {
    #[serde(flatten)]
    config: AlertConfig,
    message_texts: Vec<TextInfo>,
}

async fn read(State(state): State<Arc<AppState>>) -> Json<View> {
    let settings = state.alert_settings.read().unwrap().clone();
    Json(View {
        config: AlertConfig {
            settings,
            mail_configured: state.mail_configured,
            webhook_configured: state.webhook_configured,
            timezone: state.timezone.name().to_string(),
        },
        message_texts: shawk_common::alerts::TEXTS
            .iter()
            .map(|&(key, label, default)| TextInfo { key, label, default })
            .collect(),
    })
}

async fn write(
    State(state): State<Arc<AppState>>,
    Json(settings): Json<AlertSettings>,
) -> Result<StatusCode, StatusCode> {
    if !settings.is_valid() {
        return Err(StatusCode::BAD_REQUEST);
    }
    db::save_alert_settings(&state.pool, &settings).await.map_err(|e| {
        tracing::error!(error = %e, "database error");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    *state.alert_settings.write().unwrap() = settings;
    tracing::info!("alarm settings changed");
    Ok(StatusCode::NO_CONTENT)
}

pub async fn test(State(state): State<Arc<AppState>>) -> Json<Vec<crate::alerts::Tested>> {
    let settings = state.alert_settings.read().unwrap().clone();
    let (mailer, webhook) = &state.channels;
    Json(crate::alerts::test(mailer.as_ref(), webhook.as_ref(), &settings).await)
}

pub async fn active(State(state): State<Arc<AppState>>) -> Json<Vec<crate::alerts::Active>> {
    Json(state.alarms.read().unwrap().list())
}

#[derive(serde::Deserialize)]
pub struct Ack {
    server_id: uuid::Uuid,
    alarm: String,
}

pub async fn ack(
    State(state): State<Arc<AppState>>,
    jar: axum_extra::extract::CookieJar,
    Json(req): Json<Ack>,
) -> Result<StatusCode, StatusCode> {
    let token = jar.get(crate::session::SESSION_COOKIE).ok_or(StatusCode::UNAUTHORIZED)?;
    let user = state.session_user(token.value()).await.ok_or(StatusCode::UNAUTHORIZED)?;
    let entry = state.alarms.write().unwrap().ack(req.server_id, &req.alarm, &user);
    let entry = entry.ok_or(StatusCode::NOT_FOUND)?;
    let saved = state.alarms.read().unwrap().list();
    if let Some(a) = saved.iter().find(|a| a.reference == entry.reference) {
        if let Err(e) = db::save_open_alarm(&state.pool, a).await {
            tracing::error!(error = %e, "could not save the acknowledgement");
        }
    }
    db::record_alarm(&state.pool, &entry).await.map_err(|e| {
        tracing::error!(error = %e, "database error");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn history(
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::state::AppState>>,
) -> Result<axum::Json<Vec<shawk_common::AlarmEvent>>, axum::http::StatusCode> {
    crate::db::alarm_history(&state.pool).await.map(axum::Json).map_err(|e| {
        tracing::error!(error = %e, "database error");
        axum::http::StatusCode::INTERNAL_SERVER_ERROR
    })
}
