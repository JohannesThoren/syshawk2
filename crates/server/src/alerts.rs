//! Mail alarms through lgjt mailer (https://github.com/JohannesThoren/lgjt-mailer).

use crate::{db, state::AppState};
use chrono::{DateTime, Utc};
use shawk_common::{AlertSettings, Rule, Snapshot, Target, OFFLINE_THRESHOLD_SECS};
use std::{collections::HashMap, sync::Arc, time::Duration};
use uuid::Uuid;

/// Unsent lines kept while the mailer is unreachable.
const MAX_QUEUED: usize = 200;

/// What is known about one probe right now.
pub struct Observation {
    pub id: Uuid,
    pub name: String,
    pub last_seen: Option<DateTime<Utc>>,
    /// (what, shown as, percent)
    pub readings: Vec<(Target, String, f64)>,
}

#[derive(Default)]
struct Condition {
    active: bool,
    /// Since when the value has disagreed with `active`.
    since: Option<DateTime<Utc>>,
}

#[derive(Default)]
struct ProbeState {
    offline: bool,
    conditions: HashMap<String, Condition>,
}

/// Turns observations into the lines worth mailing: one when something breaks,
/// one when it recovers.
pub struct Engine {
    /// Silence before this is our own downtime, not the probe's.
    started: DateTime<Utc>,
    probes: HashMap<Uuid, ProbeState>,
}

impl Engine {
    pub fn new(started: DateTime<Utc>) -> Self {
        Self { started, probes: HashMap::new() }
    }

    pub fn tick(
        &mut self,
        now: DateTime<Utc>,
        settings: &AlertSettings,
        observations: &[Observation],
    ) -> Vec<String> {
        let mut lines = Vec::new();
        self.probes.retain(|id, _| observations.iter().any(|o| o.id == *id));
        for o in observations {
            // A probe that has never reported is not broken, just not installed.
            let Some(last_seen) = o.last_seen else { continue };
            let state = self.probes.entry(o.id).or_default();
            let fresh = (now - last_seen).num_seconds() <= OFFLINE_THRESHOLD_SECS;

            let offline = settings.rule(Some(o.id), &Target::Offline);
            if !offline.enabled {
                state.offline = false;
            } else if !state.offline
                && (now - last_seen.max(self.started)).num_seconds() > offline.after_secs
            {
                state.offline = true;
                lines.push(format!("LARM {}: offline", o.name));
            } else if state.offline && fresh {
                state.offline = false;
                lines.push(format!("OK {}: online igen", o.name));
            }

            if !fresh {
                // Old readings say nothing about now.
                state.conditions.values_mut().for_each(|c| c.since = None);
                continue;
            }
            for (target, label, value) in &o.readings {
                let rule = settings.rule(Some(o.id), target);
                if !rule.enabled {
                    // Switched off: forget it, without claiming it recovered.
                    state.conditions.remove(label);
                    continue;
                }
                let c = state.conditions.entry(label.clone()).or_default();
                if (*value >= rule.limit) == c.active {
                    c.since = None;
                    continue;
                }
                let since = *c.since.get_or_insert(now);
                if (now - since).num_seconds() < rule.after_secs {
                    continue;
                }
                c.active = !c.active;
                c.since = None;
                lines.push(if c.active {
                    format!("LARM {}: {label} {value:.0}% (gräns {:.0}%)", o.name, rule.limit)
                } else {
                    format!("OK {}: {label} {value:.0}%", o.name)
                });
            }
        }
        lines
    }
}

fn readings(s: &Snapshot) -> Vec<(Target, String, f64)> {
    let pct = |used: u64, total: u64| if total == 0 { 0.0 } else { used as f64 / total as f64 * 100.0 };
    let mut out = vec![
        (Target::Cpu, "cpu".to_string(), s.cpu.global_usage_pct as f64),
        (Target::Memory, "minne".to_string(), pct(s.memory.used_bytes, s.memory.total_bytes)),
    ];
    for d in s.disks.iter().filter(|d| !d.is_removable) {
        let used = d.total_bytes.saturating_sub(d.available_bytes);
        out.push((
            Target::Mount(d.mount_point.clone()),
            format!("disk {}", d.mount_point),
            pct(used, d.total_bytes),
        ));
    }
    out
}

fn subject(lines: &[String]) -> String {
    let summary = match lines {
        [one] => one.clone(),
        _ => format!("{} händelser", lines.len()),
    };
    // Probe names and mount points are free text; the mailer rejects control characters.
    format!("syshawk: {}", summary.chars().filter(|c| !c.is_control()).collect::<String>())
}

#[derive(Clone)]
pub struct Mailer {
    url: String,
    key: String,
    to: Vec<String>,
    from: Option<String>,
}

impl Mailer {
    async fn send(&self, http: &reqwest::Client, lines: &[String]) -> anyhow::Result<()> {
        let mut body = serde_json::json!({
            "to": self.to,
            "subject": subject(lines),
            "text": format!("{}\n\n{} UTC\n", lines.join("\n"), Utc::now().format("%Y-%m-%d %H:%M")),
        });
        if let Some(from) = &self.from {
            body["from"] = from.clone().into();
        }
        let res = http
            .post(format!("{}/api/send", self.url.trim_end_matches('/')))
            .bearer_auth(&self.key)
            .json(&body)
            .send()
            .await?;
        if !res.status().is_success() {
            anyhow::bail!("{}: {}", res.status(), res.text().await.unwrap_or_default());
        }
        Ok(())
    }
}

fn setting(env: &impl Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    env(key).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Where to send. `None` means mail alarms are off.
pub fn mailer(env: impl Fn(&str) -> Option<String>) -> anyhow::Result<Option<Mailer>> {
    let Some(url) = setting(&env, "ALERT_MAILER_URL") else { return Ok(None) };
    let key = setting(&env, "ALERT_MAILER_KEY")
        .ok_or_else(|| anyhow::anyhow!("ALERT_MAILER_KEY is required"))?;
    let to: Vec<String> = setting(&env, "ALERT_TO")
        .unwrap_or_default()
        .split(',')
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .collect();
    anyhow::ensure!(!to.is_empty(), "ALERT_TO is required");
    Ok(Some(Mailer { url, key, to, from: setting(&env, "ALERT_FROM") }))
}

/// Settings from the environment, used until someone saves others in a dashboard.
pub fn default_settings(env: impl Fn(&str) -> Option<String>) -> anyhow::Result<AlertSettings> {
    let number = |k: &str, default: f64| -> anyhow::Result<f64> {
        match setting(&env, k) {
            Some(v) => v.parse().map_err(|_| anyhow::anyhow!("{k} is not a number")),
            None => Ok(default),
        }
    };
    let mut s = AlertSettings::default();
    let after = number("ALERT_AFTER_SECS", 300.0)? as i64;
    let d = &mut s.defaults;
    d.cpu = Rule::new(number("ALERT_CPU_PCT", 90.0)?, after);
    d.memory = Rule::new(number("ALERT_MEM_PCT", 90.0)?, after);
    d.disk = Rule::new(number("ALERT_DISK_PCT", 90.0)?, after);
    d.offline.after_secs = number("ALERT_OFFLINE_SECS", 120.0)? as i64;
    anyhow::ensure!(s.is_valid(), "an ALERT_ limit is outside its range");
    Ok(s)
}

async fn observe(state: &AppState) -> sqlx::Result<Vec<Observation>> {
    let mut out = Vec::new();
    for row in db::list_probes(&state.pool).await? {
        let latest = db::latest_snapshot(&state.pool, row.id).await?;
        out.push(Observation {
            id: row.id,
            name: row.name,
            last_seen: row.last_seen,
            readings: latest
                .and_then(|r| r.into_snapshot().ok())
                .map_or_else(Vec::new, |s| readings(&s)),
        });
    }
    Ok(out)
}

pub async fn run(state: Arc<AppState>, mailer: Mailer) {
    // No redirects: the API key only goes where it was configured to go.
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("static client settings");
    let mut engine = Engine::new(Utc::now());
    let mut queue: Vec<String> = Vec::new();
    let mut interval = tokio::time::interval(Duration::from_secs(10));
    loop {
        interval.tick().await;
        match observe(&state).await {
            Ok(obs) => {
                let settings = state.alert_settings.read().unwrap().clone();
                queue.extend(engine.tick(Utc::now(), &settings, &obs));
            }
            Err(e) => tracing::error!(error = %e, "alarm check failed"),
        }
        queue.drain(..queue.len().saturating_sub(MAX_QUEUED));
        if queue.is_empty() {
            continue;
        }
        match mailer.send(&http, &queue).await {
            Ok(()) => {
                tracing::info!(events = queue.len(), "alarm mail queued");
                queue.clear();
            }
            Err(e) => tracing::error!(error = %e, "could not send alarm mail, will retry"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000 + secs, 0).unwrap()
    }

    struct Harness(Engine, AlertSettings);

    impl Harness {
        fn new(started: i64) -> Self {
            Self(Engine::new(at(started)), AlertSettings::default())
        }
        fn tick(&mut self, now: DateTime<Utc>, o: &[Observation]) -> Vec<String> {
            self.0.tick(now, &self.1, o)
        }
    }

    fn obs(last_seen: i64, cpu: f64, disk: f64) -> Observation {
        Observation {
            id: Uuid::from_u128(1),
            name: "tellus".into(),
            last_seen: Some(at(last_seen)),
            readings: vec![
                (Target::Cpu, "cpu".into(), cpu),
                (Target::Mount("/".into()), "disk /".into(), disk),
            ],
        }
    }

    #[test]
    fn a_short_spike_is_not_an_alarm() {
        let mut e = Harness::new(0);
        assert!(e.tick(at(0), &[obs(0, 99.0, 10.0)]).is_empty());
        assert!(e.tick(at(200), &[obs(200, 10.0, 10.0)]).is_empty());
        assert!(e.tick(at(400), &[obs(400, 99.0, 10.0)]).is_empty());
    }

    #[test]
    fn alarms_once_when_sustained_and_once_when_cleared() {
        let mut e = Harness::new(0);
        e.tick(at(0), &[obs(0, 99.0, 10.0)]);
        let fired = e.tick(at(300), &[obs(300, 95.0, 10.0)]);
        assert_eq!(fired, ["LARM tellus: cpu 95% (gräns 90%)"]);
        assert!(e.tick(at(600), &[obs(600, 95.0, 10.0)]).is_empty());
        assert!(e.tick(at(610), &[obs(610, 50.0, 10.0)]).is_empty(), "must stay low first");
        assert_eq!(e.tick(at(910), &[obs(910, 50.0, 10.0)]), ["OK tellus: cpu 50%"]);
    }

    #[test]
    fn offline_and_back_again() {
        let mut e = Harness::new(0);
        assert!(e.tick(at(100), &[obs(0, 1.0, 1.0)]).is_empty());
        assert_eq!(e.tick(at(121), &[obs(0, 1.0, 1.0)]), ["LARM tellus: offline"]);
        assert!(e.tick(at(200), &[obs(0, 1.0, 1.0)]).is_empty());
        assert_eq!(e.tick(at(210), &[obs(209, 1.0, 1.0)]), ["OK tellus: online igen"]);
    }

    #[test]
    fn a_server_restart_does_not_report_every_probe_offline() {
        let mut e = Harness::new(10_000);
        assert!(e.tick(at(10_005), &[obs(0, 1.0, 1.0)]).is_empty());
        assert_eq!(e.tick(at(10_121), &[obs(0, 1.0, 1.0)]), ["LARM tellus: offline"]);
    }

    #[test]
    fn old_readings_from_an_offline_probe_raise_nothing_else() {
        let mut e = Harness::new(0);
        e.tick(at(0), &[obs(0, 99.0, 99.0)]);
        assert_eq!(e.tick(at(600), &[obs(0, 99.0, 99.0)]), ["LARM tellus: offline"]);
    }

    #[test]
    fn each_server_and_disk_can_have_its_own_rule() {
        let id = Uuid::from_u128(1);
        let mut e = Harness::new(0);
        e.1.set(Some(id), &Target::Cpu, Rule { enabled: false, limit: 90.0, after_secs: 0 });
        e.1.set(Some(id), &Target::Mount("/".into()), Rule::new(50.0, 0));
        assert_eq!(e.tick(at(0), &[obs(0, 99.0, 60.0)]), ["LARM tellus: disk / 60% (gräns 50%)"]);
        assert!(e.tick(at(10), &[obs(10, 99.0, 60.0)]).is_empty(), "cpu alarm is off");
    }

    #[test]
    fn switched_off_offline_alarm_stays_quiet() {
        let mut e = Harness::new(0);
        e.1.defaults.offline.enabled = false;
        assert!(e.tick(at(1000), &[obs(0, 1.0, 1.0)]).is_empty());
    }

    #[tokio::test]
    async fn sends_what_the_mailer_expects() {
        use axum::{http::HeaderMap, routing::post, Json, Router};
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let app = Router::new().route(
            "/api/send",
            post(move |h: HeaderMap, Json(body): Json<serde_json::Value>| async move {
                tx.send((h["authorization"].to_str().unwrap().to_string(), body)).await.unwrap();
                axum::http::StatusCode::ACCEPTED
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let env = |k: &str| match k {
            "ALERT_MAILER_URL" => Some(url.clone()),
            "ALERT_MAILER_KEY" => Some("key".into()),
            "ALERT_TO" => Some("a@example.com, b@example.com".into()),
            _ => None,
        };
        let mailer = mailer(env).unwrap().unwrap();
        assert_eq!(default_settings(env).unwrap(), AlertSettings::default());
        mailer.send(&reqwest::Client::new(), &["LARM t: offline".into()]).await.unwrap();

        let (auth, body) = rx.recv().await.unwrap();
        assert_eq!(auth, "Bearer key");
        assert_eq!(body["to"], serde_json::json!(["a@example.com", "b@example.com"]));
        assert_eq!(body["subject"], "syshawk: LARM t: offline");
        assert!(body.get("from").is_none(), "the mailer rejects unknown or empty senders");
    }

    #[test]
    fn subject_is_safe_and_summarises() {
        assert_eq!(subject(&["LARM a\r\nb: offline".into()]), "syshawk: LARM ab: offline");
        assert_eq!(subject(&["x".into(), "y".into()]), "syshawk: 2 händelser");
    }
}
