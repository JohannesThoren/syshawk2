use chrono::{DateTime, Utc};
use serde_json::Value as Json;
use shawk_common::{
    AlertSettings, CpuInfo, DiskInfo, LoadAverage, MemoryInfo, NetworkInfo, ProcessInfo, Snapshot,
};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, sqlx::FromRow)]
pub struct ProbeRow {
    pub id: Uuid,
    pub name: String,
    pub token_hash: String,
    pub created_at: DateTime<Utc>,
    pub last_seen: Option<DateTime<Utc>>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct SnapshotRow {
    pub time: DateTime<Utc>,
    pub probe_id: Uuid,
    pub hostname: String,
    pub uptime_secs: i64,
    pub cpu_global_pct: f32,
    pub cpu_per_core_pct: Json,
    pub cpu_core_count: i32,
    pub cpu_brand: String,
    pub mem_total_bytes: i64,
    pub mem_used_bytes: i64,
    pub swap_total_bytes: i64,
    pub swap_used_bytes: i64,
    pub disks: Json,
    pub network: Json,
    pub processes: Json,
    pub load1: f64,
    pub load5: f64,
    pub load15: f64,
    pub services: Json,
    pub temperatures: Json,
}

impl SnapshotRow {
    pub fn into_snapshot(self) -> anyhow::Result<Snapshot> {
        Ok(Snapshot {
            hostname: self.hostname,
            timestamp: self.time,
            uptime_secs: self.uptime_secs as u64,
            cpu: CpuInfo {
                global_usage_pct: self.cpu_global_pct,
                per_core_usage_pct: serde_json::from_value(self.cpu_per_core_pct)?,
                core_count: self.cpu_core_count as usize,
                brand: self.cpu_brand,
            },
            memory: MemoryInfo {
                total_bytes: self.mem_total_bytes as u64,
                used_bytes: self.mem_used_bytes as u64,
                swap_total_bytes: self.swap_total_bytes as u64,
                swap_used_bytes: self.swap_used_bytes as u64,
            },
            disks: serde_json::from_value::<Vec<DiskInfo>>(self.disks)?,
            network: serde_json::from_value::<Vec<NetworkInfo>>(self.network)?,
            processes: serde_json::from_value::<Vec<ProcessInfo>>(self.processes)?,
            process_names: Vec::new(),
            services: serde_json::from_value(self.services)?,
            temperatures: serde_json::from_value(self.temperatures)?,
            load_average: LoadAverage {
                one: self.load1,
                five: self.load5,
                fifteen: self.load15,
            },
        })
    }
}

pub async fn find_probe_by_token_hash(pool: &PgPool, token_hash: &str) -> sqlx::Result<Option<ProbeRow>> {
    sqlx::query_as::<_, ProbeRow>("SELECT * FROM probes WHERE token_hash = $1")
        .bind(token_hash)
        .fetch_optional(pool)
        .await
}

pub async fn create_probe(pool: &PgPool, name: &str, token_hash: &str) -> sqlx::Result<ProbeRow> {
    sqlx::query_as::<_, ProbeRow>(
        "INSERT INTO probes (name, token_hash) VALUES ($1, $2) RETURNING *",
    )
    .bind(name)
    .bind(token_hash)
    .fetch_one(pool)
    .await
}

pub async fn delete_probe(pool: &PgPool, probe_id: Uuid) -> sqlx::Result<bool> {
    let result = sqlx::query("DELETE FROM probes WHERE id = $1")
        .bind(probe_id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn list_probes(pool: &PgPool) -> sqlx::Result<Vec<ProbeRow>> {
    sqlx::query_as::<_, ProbeRow>("SELECT * FROM probes ORDER BY name")
        .fetch_all(pool)
        .await
}

pub async fn touch_last_seen(pool: &PgPool, probe_id: Uuid, at: DateTime<Utc>) -> sqlx::Result<()> {
    sqlx::query("UPDATE probes SET last_seen = $1 WHERE id = $2")
        .bind(at)
        .bind(probe_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn insert_snapshot(pool: &PgPool, probe_id: Uuid, s: &Snapshot) -> sqlx::Result<()> {
    sqlx::query(
        r#"
        INSERT INTO snapshots (
            time, probe_id, hostname, uptime_secs,
            cpu_global_pct, cpu_per_core_pct, cpu_core_count, cpu_brand,
            mem_total_bytes, mem_used_bytes, swap_total_bytes, swap_used_bytes,
            disks, network, processes, load1, load5, load15, services, temperatures
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)
        "#,
    )
    .bind(s.timestamp)
    .bind(probe_id)
    .bind(&s.hostname)
    .bind(s.uptime_secs as i64)
    .bind(s.cpu.global_usage_pct)
    .bind(serde_json::to_value(&s.cpu.per_core_usage_pct).unwrap())
    .bind(s.cpu.core_count as i32)
    .bind(&s.cpu.brand)
    .bind(s.memory.total_bytes as i64)
    .bind(s.memory.used_bytes as i64)
    .bind(s.memory.swap_total_bytes as i64)
    .bind(s.memory.swap_used_bytes as i64)
    .bind(serde_json::to_value(&s.disks).unwrap())
    .bind(serde_json::to_value(&s.network).unwrap())
    .bind(serde_json::to_value(&s.processes).unwrap())
    .bind(s.load_average.one)
    .bind(s.load_average.five)
    .bind(s.load_average.fifteen)
    .bind(serde_json::to_value(&s.services).unwrap())
    .bind(serde_json::to_value(&s.temperatures).unwrap())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn latest_snapshot(pool: &PgPool, probe_id: Uuid) -> sqlx::Result<Option<SnapshotRow>> {
    sqlx::query_as::<_, SnapshotRow>(
        "SELECT * FROM snapshots WHERE probe_id = $1 ORDER BY time DESC LIMIT 1",
    )
    .bind(probe_id)
    .fetch_optional(pool)
    .await
}

pub async fn first_snapshot_since(
    pool: &PgPool,
    probe_id: Uuid,
    since: DateTime<Utc>,
) -> sqlx::Result<Option<SnapshotRow>> {
    sqlx::query_as::<_, SnapshotRow>(
        "SELECT * FROM snapshots WHERE probe_id = $1 AND time >= $2 ORDER BY time ASC LIMIT 1",
    )
    .bind(probe_id)
    .bind(since)
    .fetch_optional(pool)
    .await
}

pub async fn history(
    pool: &PgPool,
    probe_id: Uuid,
    since: DateTime<Utc>,
) -> sqlx::Result<Vec<SnapshotRow>> {
    sqlx::query_as::<_, SnapshotRow>(
        "SELECT * FROM snapshots WHERE probe_id = $1 AND time >= $2 ORDER BY time ASC",
    )
    .bind(probe_id)
    .bind(since)
    .fetch_all(pool)
    .await
}

#[derive(sqlx::FromRow)]
pub struct TrendRow {
    pub bucket: i64,
    pub cpu: Option<f64>,
    pub mem: Option<f64>,
    pub disk: Option<f64>,
    pub rx: Option<f64>,
    pub tx: Option<f64>,
}

pub async fn newest_rollup(pool: &PgPool, probe_id: Uuid) -> sqlx::Result<Option<DateTime<Utc>>> {
    sqlx::query_scalar("SELECT max(time) FROM rollups WHERE probe_id = $1")
        .bind(probe_id)
        .fetch_one(pool)
        .await
}

/// (Re)summarises every bucket from `since`, which must be the start of one.
pub async fn roll_up(
    pool: &PgPool,
    probe_id: Uuid,
    since: DateTime<Utc>,
    bucket_secs: i64,
) -> sqlx::Result<()> {
    sqlx::query(
        r#"
        WITH samples AS (
            SELECT
                time,
                extract(epoch FROM time - lag(time) OVER (ORDER BY time))::float8 AS secs,
                cpu_global_pct::float8 AS cpu,
                (mem_used_bytes * 100.0 / NULLIF(mem_total_bytes, 0))::float8 AS mem,
                (SELECT (1 - (d->>'available_bytes')::float8
                             / NULLIF((d->>'total_bytes')::float8, 0)) * 100
                   FROM jsonb_array_elements(disks) d
                  ORDER BY d->>'mount_point' <> '/' LIMIT 1) AS disk,
                (SELECT sum((n->>'bytes_received_delta')::float8)
                   FROM jsonb_array_elements(network) n) AS rx,
                (SELECT sum((n->>'bytes_transmitted_delta')::float8)
                   FROM jsonb_array_elements(network) n) AS tx
            FROM snapshots
            -- Reaches a little further back to know the gap before the first sample.
            WHERE probe_id = $1 AND time >= $2 - INTERVAL '2 minutes'
        ),
        -- After a gap a delta covers an unknown time, so it gives no rate.
        rated AS (
            SELECT *, CASE WHEN secs BETWEEN 0.5 AND 120 THEN secs END AS span FROM samples
            WHERE time >= $2
        )
        INSERT INTO rollups (probe_id, time, cpu, mem, disk, rx, tx)
        SELECT
            $1, to_timestamp(floor(extract(epoch FROM time) / $3) * $3),
            max(cpu), max(mem), max(disk), max(rx / span), max(tx / span)
        FROM rated
        GROUP BY 2
        ON CONFLICT (probe_id, time) DO UPDATE SET
            cpu = EXCLUDED.cpu, mem = EXCLUDED.mem, disk = EXCLUDED.disk,
            rx = EXCLUDED.rx, tx = EXCLUDED.tx
        "#,
    )
    .bind(probe_id)
    .bind(since)
    .bind(bucket_secs)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_rollups_before(pool: &PgPool, before: DateTime<Utc>) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM rollups WHERE time < $1")
        .bind(before)
        .execute(pool)
        .await?;
    Ok(())
}

/// One row per bucket that has data; `bucket` counts buckets since 1970.
pub async fn trend(
    pool: &PgPool,
    probe_id: Uuid,
    since: DateTime<Utc>,
    bucket_secs: i64,
) -> sqlx::Result<Vec<TrendRow>> {
    sqlx::query_as::<_, TrendRow>(
        r#"
        SELECT
            floor(extract(epoch FROM time) / $3)::bigint AS bucket,
            max(cpu) AS cpu, max(mem) AS mem, max(disk) AS disk,
            max(rx) AS rx, max(tx) AS tx
        FROM rollups
        WHERE probe_id = $1 AND time >= $2
        GROUP BY 1
        ORDER BY 1
        "#,
    )
    .bind(probe_id)
    .bind(since)
    .bind(bucket_secs)
    .fetch_all(pool)
    .await
}

pub async fn load_alert_settings(pool: &PgPool) -> sqlx::Result<Option<AlertSettings>> {
    let row: Option<(sqlx::types::Json<AlertSettings>,)> =
        sqlx::query_as("SELECT data FROM alert_settings")
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(data,)| data.0))
}

pub async fn save_alert_settings(pool: &PgPool, settings: &AlertSettings) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO alert_settings (data) VALUES ($1)
         ON CONFLICT (only_row) DO UPDATE SET data = $1",
    )
    .bind(sqlx::types::Json(settings))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn record_alarm(pool: &PgPool, e: &crate::alerts::Event) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO alarm_events (time, probe_id, server, alarm, status, message)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(e.time)
    .bind(e.server_id)
    .bind(&e.server)
    .bind(&e.alarm)
    .bind(e.status)
    .bind(&e.line)
    .execute(pool)
    .await?;
    Ok(())
}

/// Newest first.
pub async fn alarm_history(pool: &PgPool) -> sqlx::Result<Vec<shawk_common::AlarmEvent>> {
    let rows: Vec<(DateTime<Utc>, String, String, String, String)> = sqlx::query_as(
        "SELECT time, server, alarm, status, message FROM alarm_events
         ORDER BY time DESC, id DESC LIMIT 200",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(time, server, alarm, status, message)| shawk_common::AlarmEvent {
            time, server, alarm, status, message,
        })
        .collect())
}

pub async fn delete_alarms_before(pool: &PgPool, before: DateTime<Utc>) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM alarm_events WHERE time < $1")
        .bind(before)
        .execute(pool)
        .await?;
    Ok(())
}

/// The silences that are still running.
pub async fn silences(pool: &PgPool) -> sqlx::Result<std::collections::HashMap<Uuid, DateTime<Utc>>> {
    let rows: Vec<(Uuid, DateTime<Utc>)> =
        sqlx::query_as("SELECT probe_id, until FROM silences WHERE until > now()")
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().collect())
}

/// `None` ends the silence.
pub async fn set_silence(pool: &PgPool, probe_id: Uuid, until: Option<DateTime<Utc>>) -> sqlx::Result<()> {
    match until {
        Some(until) => {
            sqlx::query(
                "INSERT INTO silences (probe_id, until) VALUES ($1, $2)
                 ON CONFLICT (probe_id) DO UPDATE SET until = $2",
            )
            .bind(probe_id)
            .bind(until)
            .execute(pool)
            .await?
        }
        None => {
            sqlx::query("DELETE FROM silences WHERE probe_id = $1")
                .bind(probe_id)
                .execute(pool)
                .await?
        }
    };
    Ok(())
}

pub async fn rename_probe(pool: &PgPool, probe_id: Uuid, name: &str) -> sqlx::Result<bool> {
    let result = sqlx::query("UPDATE probes SET name = $2 WHERE id = $1")
        .bind(probe_id)
        .bind(name)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn save_open_alarm(pool: &PgPool, a: &crate::alerts::Active) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO open_alarms (server_id, alarm, server, status, message, since, ref, acked_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (server_id, alarm)
         DO UPDATE SET server = $3, status = $4, message = $5, ref = $7, acked_by = $8",
    )
    .bind(a.server_id)
    .bind(&a.alarm)
    .bind(&a.server)
    .bind(a.status)
    .bind(&a.message)
    .bind(a.since)
    .bind(&a.reference)
    .bind(&a.acked_by)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_open_alarm(pool: &PgPool, server_id: Uuid, alarm: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM open_alarms WHERE server_id = $1 AND alarm = $2")
        .bind(server_id)
        .bind(alarm)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn open_alarms(pool: &PgPool) -> sqlx::Result<Vec<crate::alerts::Active>> {
    type Row = (Uuid, String, String, String, String, DateTime<Utc>, String, Option<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT server_id, alarm, server, status, message, since, ref, acked_by FROM open_alarms",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(server_id, alarm, server, status, message, since, reference, acked_by)| {
            crate::alerts::Active {
                server_id,
                alarm,
                server,
                status: if status == "critical" { "critical" } else { "warning" },
                message,
                since,
                reference,
                acked_by,
            }
        })
        .collect())
}

pub async fn load_webhook_queue(pool: &PgPool) -> sqlx::Result<Vec<serde_json::Value>> {
    let saved: Option<sqlx::types::Json<Vec<serde_json::Value>>> =
        sqlx::query_scalar("SELECT events FROM webhook_queue").fetch_optional(pool).await?;
    Ok(saved.map(|j| j.0).unwrap_or_default())
}

pub async fn save_webhook_queue(pool: &PgPool, events: &[serde_json::Value]) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO webhook_queue (events) VALUES ($1) ON CONFLICT (id) DO UPDATE SET events = $1",
    )
    .bind(sqlx::types::Json(events))
    .execute(pool)
    .await?;
    Ok(())
}
