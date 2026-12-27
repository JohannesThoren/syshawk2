use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A single point-in-time snapshot of a monitored host, sent by the probe.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub hostname: String,
    pub timestamp: DateTime<Utc>,
    pub uptime_secs: u64,
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub disks: Vec<DiskInfo>,
    pub network: Vec<NetworkInfo>,
    pub processes: Vec<ProcessInfo>,
    /// Every process name, for the "is it running" alarms. Empty from older probes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub process_names: Vec<String>,
    pub load_average: LoadAverage,
    /// systemd services and containers. Empty from older probes.
    #[serde(default)]
    pub services: Vec<ServiceInfo>,
    /// Hardware sensors. Empty where there are none, as in most virtual machines.
    #[serde(default)]
    pub temperatures: Vec<Temperature>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Temperature {
    pub label: String,
    pub celsius: f32,
}

/// A service or container. `name` is what an alarm watches: `service:nginx` or
/// `docker:web`. The bare `service:` and `docker:` entries only say that the
/// probe could list that kind at all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceInfo {
    pub name: String,
    pub up: bool,
    /// As systemd or Docker words it.
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuInfo {
    pub global_usage_pct: f32,
    pub per_core_usage_pct: Vec<f32>,
    pub core_count: usize,
    pub brand: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskInfo {
    pub mount_point: String,
    pub name: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub file_system: String,
    pub is_removable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkInfo {
    pub interface_name: String,
    pub bytes_received_total: u64,
    pub bytes_transmitted_total: u64,
    /// Delta since the previous snapshot, used for computing throughput.
    pub bytes_received_delta: u64,
    pub bytes_transmitted_delta: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub cpu_usage_pct: f32,
    pub memory_bytes: u64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadAverage {
    pub one: f64,
    pub five: f64,
    pub fifteen: f64,
}

/// Body the probe POSTs to the server on every collection interval.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestRequest {
    pub snapshot: Snapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestResponse {
    pub accepted: bool,
}

/// Server-side view of a registered probe, returned to the dashboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeSummary {
    pub id: Uuid,
    pub name: String,
    pub hostname: Option<String>,
    pub status: ProbeStatus,
    pub last_seen: Option<DateTime<Utc>>,
    pub latest: Option<Snapshot>,
    /// Set while its alarms are silenced.
    #[serde(default)]
    pub silenced_until: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeStatus {
    Online,
    Offline,
    /// Registered but has never sent a snapshot.
    Pending,
}

/// Request body for registering a new probe from the dashboard/admin API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterProbeRequest {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterProbeResponse {
    pub id: Uuid,
    pub name: String,
    /// Plaintext token - shown once, never retrievable again.
    pub token: String,
}

/// Silence threshold, in seconds, after which a probe is considered offline.
pub const OFFLINE_THRESHOLD_SECS: i64 = 30;

/// Messages broadcast to dashboard clients over the WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsEvent {
    Snapshot { probe_id: Uuid, snapshot: Snapshot },
    StatusChanged { probe_id: Uuid, status: ProbeStatus },
}

pub mod trend;
pub use trend::{Range, TrendPoint, TrendValues};
pub mod alerts;
pub use alerts::{AlertConfig, AlertSettings, Limits, MailSettings, Overrides, Rule, Target, WebhookSettings};

/// One entry in the alarm history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlarmEvent {
    pub time: DateTime<Utc>,
    pub server: String,
    pub alarm: String,
    /// "critical", "warning" or "ok".
    pub status: String,
    pub message: String,
}
