use crate::{auth::hash_token, db, state::AppState};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    routing::{post, MethodRouter},
    Json,
};
use chrono::Utc;
use shawk_common::{IngestRequest, IngestResponse, WsEvent};
use std::sync::Arc;

/// Far above a real snapshot, far below what would fill the database quickly.
const MAX_SNAPSHOT_BYTES: usize = 256 * 1024;

pub fn route() -> MethodRouter<Arc<AppState>> {
    post(ingest).layer(DefaultBodyLimit::max(MAX_SNAPSHOT_BYTES))
}

async fn ingest(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(mut req): Json<IngestRequest>,
) -> Result<Json<IngestResponse>, StatusCode> {
    let token = bearer_token(&headers).ok_or(StatusCode::UNAUTHORIZED)?;
    let token_hash = hash_token(&token);

    let probe = db::find_probe_by_token_hash(&state.pool, &token_hash)
        .await
        .map_err(internal_error)?
        .ok_or(StatusCode::UNAUTHORIZED)?;

    let now = Utc::now();
    // The server's clock decides: a probe must not write into the past or future.
    req.snapshot.timestamp = now;
    db::insert_snapshot(&state.pool, probe.id, &req.snapshot)
        .await
        .map_err(internal_error)?;
    db::touch_last_seen(&state.pool, probe.id, now)
        .await
        .map_err(internal_error)?;

    {
        let mut live = state.live.write().unwrap();
        let next = crate::alerts::Live::new(live.get(&probe.id), now, &req.snapshot);
        live.insert(probe.id, next);
    }
    // Only the alarms need every process name.
    req.snapshot.process_names = Vec::new();

    // Best-effort broadcast to any connected dashboards; ignore if nobody's listening.
    let _ = state.events.send(WsEvent::Snapshot {
        probe_id: probe.id,
        snapshot: req.snapshot,
    });

    Ok(Json(IngestResponse { accepted: true }))
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let value = headers.get("authorization")?.to_str().ok()?;
    value.strip_prefix("Bearer ").map(|s| s.to_string())
}

fn internal_error(e: sqlx::Error) -> StatusCode {
    tracing::error!(error = %e, "database error");
    StatusCode::INTERNAL_SERVER_ERROR
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request, Router};
    use tower::ServiceExt;

    #[tokio::test]
    async fn oversized_snapshots_are_refused() {
        let pool = sqlx::PgPool::connect_lazy("postgres://x:x@localhost/x").unwrap();
        let state = Arc::new(AppState::new(
            pool, String::new(), "g".into(), "http://localhost".parse().unwrap(), vec![],
        ));
        let app = Router::new().route("/api/ingest", route()).with_state(state);
        let res = app
            .oneshot(
                Request::post("/api/ingest")
                    .header("authorization", "Bearer x")
                    .header("content-type", "application/json")
                    .body(Body::from(vec![b' '; MAX_SNAPSHOT_BYTES + 1]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }
}
