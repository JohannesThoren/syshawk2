use crate::{
    checks::{self, Check, CheckResult},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use std::sync::Arc;
use uuid::Uuid;

#[derive(serde::Serialize)]
pub struct CheckView {
    #[serde(flatten)]
    check: Check,
    /// `null` until it has run.
    result: Option<CheckResult>,
}

#[derive(serde::Deserialize)]
pub struct NewCheck {
    name: String,
    kind: String,
    target: String,
}

fn internal(e: sqlx::Error) -> StatusCode {
    tracing::error!(error = %e, "database error");
    StatusCode::INTERNAL_SERVER_ERROR
}

pub async fn list(State(state): State<Arc<AppState>>) -> Result<Json<Vec<CheckView>>, StatusCode> {
    let all = checks::list(&state.pool).await.map_err(internal)?;
    let results = state.check_results.read().unwrap();
    Ok(Json(
        all.into_iter()
            .map(|check| CheckView { result: results.get(&check.id).cloned(), check })
            .collect(),
    ))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Json(req): Json<NewCheck>,
) -> Result<StatusCode, StatusCode> {
    let (name, target) = (req.name.trim(), req.target.trim());
    if name.is_empty()
        || name.len() > 64
        || name.chars().any(char::is_control)
        || !checks::valid_target(&req.kind, target)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if checks::list(&state.pool).await.map_err(internal)?.len() >= checks::MAX_CHECKS {
        return Err(StatusCode::CONFLICT);
    }
    sqlx::query("INSERT INTO checks (id, name, kind, target) VALUES ($1, $2, $3, $4)")
        .bind(Uuid::new_v4())
        .bind(name)
        .bind(&req.kind)
        .bind(target)
        .execute(&state.pool)
        .await
        .map_err(internal)?;
    Ok(StatusCode::CREATED)
}

pub async fn remove(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, StatusCode> {
    let done = sqlx::query("DELETE FROM checks WHERE id = $1")
        .bind(id)
        .execute(&state.pool)
        .await
        .map_err(internal)?;
    if done.rows_affected() > 0 {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}
