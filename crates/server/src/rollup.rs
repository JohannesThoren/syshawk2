//! Keeps the `rollups` table up to date with the raw snapshots.

use crate::{db, state::AppState};
use chrono::{DateTime, Utc};
use std::{sync::Arc, time::Duration};

pub const BUCKET_SECS: i64 = 5 * 60;
/// As long as the raw snapshots are kept.
const KEEP_DAYS: i64 = 30;

/// Where to start: the newest summary (it may be half full), else all we keep.
fn resume_from(newest: Option<DateTime<Utc>>, now: DateTime<Utc>) -> DateTime<Utc> {
    let oldest = now - chrono::Duration::days(KEEP_DAYS);
    let from = newest.map_or(oldest, |t| t.max(oldest));
    // A bucket is always summed from its start.
    let aligned = from.timestamp().div_euclid(BUCKET_SECS) * BUCKET_SECS;
    DateTime::from_timestamp(aligned, 0).unwrap_or(from)
}

async fn roll_up_all(state: &AppState) -> sqlx::Result<()> {
    let now = Utc::now();
    for probe in db::list_probes(&state.pool).await? {
        let newest = db::newest_rollup(&state.pool, probe.id).await?;
        db::roll_up(&state.pool, probe.id, resume_from(newest, now), BUCKET_SECS).await?;
    }
    db::delete_rollups_before(&state.pool, now - chrono::Duration::days(KEEP_DAYS)).await
}

pub async fn run(state: Arc<AppState>) {
    let mut interval = tokio::time::interval(Duration::from_secs(60));
    loop {
        interval.tick().await;
        if let Err(e) = roll_up_all(&state).await {
            tracing::error!(error = %e, "could not summarise history");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumes_from_the_start_of_a_bucket_within_what_is_kept() {
        let at = |s| DateTime::from_timestamp(s, 0).unwrap();
        let now = at(10_000_000);
        assert_eq!(resume_from(Some(at(9_999_901)), now), at(9_999_900));
        assert_eq!(resume_from(None, now), at(7_407_900));
        assert_eq!(resume_from(Some(at(0)), now), at(7_407_900));
    }
}
