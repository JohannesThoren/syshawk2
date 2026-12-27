use crate::{auth, db, state::AppState};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use shawk_common::{
    OFFLINE_THRESHOLD_SECS, ProbeStatus, ProbeSummary, Range, RegisterProbeRequest,
    RegisterProbeResponse, TrendPoint, TrendValues,
};
use std::sync::Arc;
use uuid::Uuid;

fn clean_name(name: &str) -> Result<&str, StatusCode> {
    let name = name.trim();
    if name.is_empty() || name.len() > 64 || name.chars().any(char::is_control) {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(name)
}

fn require_admin(state: &AppState, headers: &HeaderMap) -> Result<(), StatusCode> {
    let provided = headers
        .get("x-admin-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if auth::admin_token_matches(provided, &state.admin_token) {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

fn status_from_last_seen(last_seen: Option<chrono::DateTime<Utc>>) -> ProbeStatus {
    match last_seen {
        None => ProbeStatus::Pending,
        Some(ts) => {
            if (Utc::now() - ts).num_seconds() <= OFFLINE_THRESHOLD_SECS {
                ProbeStatus::Online
            } else {
                ProbeStatus::Offline
            }
        }
    }
}

pub async fn register(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<RegisterProbeRequest>,
) -> Result<Json<RegisterProbeResponse>, StatusCode> {
    require_admin(&state, &headers)?;
    create(&state, &req.name).await
}

/// The same from the dashboard: mounted behind the session check.
pub async fn register_from_dashboard(
    State(state): State<Arc<AppState>>,
    Json(req): Json<RegisterProbeRequest>,
) -> Result<Json<RegisterProbeResponse>, StatusCode> {
    create(&state, &req.name).await
}

async fn create(state: &AppState, name: &str) -> Result<Json<RegisterProbeResponse>, StatusCode> {
    let name = clean_name(name)?;

    let (token, token_hash) = auth::generate_token();
    let row = db::create_probe(&state.pool, name, &token_hash)
        .await
        .map_err(internal_error)?;
    tracing::info!(id = %row.id, name = %row.name, "probe registered");

    Ok(Json(RegisterProbeResponse {
        id: row.id,
        name: row.name,
        token,
    }))
}

/// Removes a probe and its history; its token stops working immediately.
pub async fn remove(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &headers)?;
    delete(&state, id).await
}

/// The same from the dashboard: mounted behind the session check.
pub async fn remove_from_dashboard(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, StatusCode> {
    delete(&state, id).await
}

async fn delete(state: &AppState, id: Uuid) -> Result<StatusCode, StatusCode> {
    if db::delete_probe(&state.pool, id).await.map_err(internal_error)? {
        tracing::info!(%id, "probe removed");
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

pub async fn rename(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<RegisterProbeRequest>,
) -> Result<StatusCode, StatusCode> {
    let name = clean_name(&req.name)?;
    if db::rename_probe(&state.pool, id, name).await.map_err(internal_error)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

#[derive(serde::Deserialize)]
pub struct SilenceRequest {
    /// 0 ends the silence.
    minutes: u32,
}

pub async fn silence(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<SilenceRequest>,
) -> Result<StatusCode, StatusCode> {
    // A week at most, so that a forgotten silence ends by itself.
    if req.minutes > 7 * 24 * 60 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let until = (req.minutes > 0).then(|| Utc::now() + chrono::Duration::minutes(req.minutes.into()));
    match db::set_silence(&state.pool, id, until).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        // No such server.
        Err(sqlx::Error::Database(e)) if e.is_foreign_key_violation() => Err(StatusCode::NOT_FOUND),
        Err(e) => Err(internal_error(e)),
    }
}

pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ProbeSummary>>, StatusCode> {
    let rows = db::list_probes(&state.pool).await.map_err(internal_error)?;
    let mut out = Vec::with_capacity(rows.len());
    let silences = db::silences(&state.pool).await.map_err(internal_error)?;

    for row in rows {
        let latest_row = db::latest_snapshot(&state.pool, row.id)
            .await
            .map_err(internal_error)?;
        let latest = match latest_row {
            Some(r) => Some(r.into_snapshot().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?),
            None => None,
        };
        out.push(ProbeSummary {
            id: row.id,
            name: row.name,
            hostname: latest.as_ref().map(|s| s.hostname.clone()),
            status: status_from_last_seen(row.last_seen),
            last_seen: row.last_seen,
            latest,
            silenced_until: silences.get(&row.id).copied(),
        });
    }

    Ok(Json(out))
}

pub async fn history(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<shawk_common::Snapshot>>, StatusCode> {
    let since = Utc::now() - chrono::Duration::hours(1);
    let rows = db::history(&state.pool, id, since)
        .await
        .map_err(internal_error)?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(row.into_snapshot().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?);
    }
    Ok(Json(out))
}

#[derive(serde::Deserialize)]
pub struct TrendQuery {
    range: Range,
}

pub async fn trend(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Query(query): Query<TrendQuery>,
) -> Result<Json<Vec<TrendPoint>>, StatusCode> {
    let size = query.range.bucket_secs();
    // The newest bucket is the one now falls in.
    let first = Utc::now().timestamp().div_euclid(size) - query.range.buckets() + 1;
    let since = DateTime::from_timestamp(first * size, 0).ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = db::trend(&state.pool, id, since, size).await.map_err(internal_error)?;
    Ok(Json(fill(rows, first, query.range)))
}

/// Every bucket of the range in order, so that outages show as holes.
fn fill(rows: Vec<db::TrendRow>, first: i64, range: Range) -> Vec<TrendPoint> {
    let mut rows = rows.into_iter().peekable();
    (first..first + range.buckets())
        .filter_map(|bucket| {
            while rows.next_if(|r| r.bucket < bucket).is_some() {}
            let values = rows.next_if(|r| r.bucket == bucket).map(|r| TrendValues {
                cpu: r.cpu,
                mem: r.mem,
                disk: r.disk,
                rx: r.rx,
                tx: r.tx,
            });
            let time = DateTime::from_timestamp(bucket * range.bucket_secs(), 0)?;
            Some(TrendPoint { time, values: values.unwrap_or_default() })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(bucket: i64, cpu: f64) -> db::TrendRow {
        db::TrendRow { bucket, cpu: Some(cpu), mem: None, disk: None, rx: None, tx: None }
    }

    #[test]
    fn a_trend_has_every_bucket_and_holes_where_data_is_missing() {
        let points = fill(vec![row(99, 1.0), row(101, 2.0)], 100, Range::Day);
        assert_eq!(points.len(), 288);
        assert_eq!(points[0].values.cpu, None);
        assert_eq!(points[1].values.cpu, Some(2.0));
        assert_eq!(points[1].time.timestamp(), 101 * 300);
    }
}

fn internal_error(e: sqlx::Error) -> StatusCode {
    tracing::error!(error = %e, "database error");
    StatusCode::INTERNAL_SERVER_ERROR
}
