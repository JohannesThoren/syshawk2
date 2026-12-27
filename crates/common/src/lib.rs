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
    pub load_average: LoadAverage,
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

/// When to raise an alarm. Editable from the web and terminal dashboards.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AlertLimits {
    pub cpu_pct: f64,
    pub mem_pct: f64,
    pub disk_pct: f64,
    /// How long a value must stay above (or below) its limit before mailing.
    pub after_secs: i64,
    /// Silence before a probe is reported offline.
    pub offline_secs: i64,
}

impl Default for AlertLimits {
    fn default() -> Self {
        Self { cpu_pct: 90.0, mem_pct: 90.0, disk_pct: 90.0, after_secs: 300, offline_secs: 120 }
    }
}

impl AlertLimits {
    pub fn is_valid(&self) -> bool {
        [self.cpu_pct, self.mem_pct, self.disk_pct]
            .iter()
            .all(|p| (1.0..=100.0).contains(p))
            && (0..=86_400).contains(&self.after_secs)
            && (OFFLINE_THRESHOLD_SECS..=86_400).contains(&self.offline_secs)
    }
}

/// Response of `GET /api/alerts`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertConfig {
    pub limits: AlertLimits,
    /// False when the server has no mailer configured.
    pub mail_enabled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_outside_their_range_are_invalid() {
        let ok = AlertLimits::default();
        assert!(ok.is_valid());
        assert!(!AlertLimits { cpu_pct: 0.0, ..ok }.is_valid());
        assert!(!AlertLimits { mem_pct: 101.0, ..ok }.is_valid());
        assert!(!AlertLimits { disk_pct: f64::NAN, ..ok }.is_valid());
        assert!(!AlertLimits { after_secs: -1, ..ok }.is_valid());
        assert!(!AlertLimits { offline_secs: 10, ..ok }.is_valid());
    }
}
