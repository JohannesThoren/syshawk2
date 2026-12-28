//! Alarms, mailed through lgjt mailer (https://github.com/JohannesThoren/lgjt-mailer)
//! and/or posted to a webhook.

use crate::{db, state::AppState};
use chrono::{DateTime, Datelike, Timelike, Utc};
use serde::Serialize;
use shawk_common::{AlertSettings, Rule, ServiceInfo, Snapshot, Target, OFFLINE_THRESHOLD_SECS};
use std::{collections::{HashMap, HashSet}, sync::Arc, time::Duration};
use uuid::Uuid;

/// How long the alarm history is kept.
const HISTORY_DAYS: i64 = 90;

/// Unsent lines kept while the mailer is unreachable.
const MAX_QUEUED: usize = 200;

/// What only the live ingest stream knows, kept in memory.
#[derive(Clone)]
pub struct Live {
    pub at: DateTime<Utc>,
    /// (down, up) over all real interfaces. `None` until a second snapshot.
    pub bytes_per_sec: Option<(f64, f64)>,
    pub processes: Vec<String>,
    pub services: Vec<ServiceInfo>,
}

impl Live {
    pub fn new(previous: Option<&Live>, now: DateTime<Utc>, s: &Snapshot) -> Self {
        // Loopback and container plumbing would count the same bytes twice.
        let real = s.network.iter().filter(|n| {
            !["lo", "veth", "br-", "docker"].iter().any(|p| n.interface_name.starts_with(p))
        });
        let (down, up) = real.fold((0u64, 0u64), |(down, up), n| {
            (
                down.saturating_add(n.bytes_received_delta),
                up.saturating_add(n.bytes_transmitted_delta),
            )
        });
        let secs = previous.map(|p| (now - p.at).num_milliseconds() as f64 / 1000.0);
        Self {
            at: now,
            // After a gap the delta covers an unknown time.
            bytes_per_sec: secs
                .filter(|s| (1.0..=120.0).contains(s))
                .map(|s| (down as f64 / s, up as f64 / s)),
            processes: s.process_names.iter().take(4000).cloned().collect(),
            services: s.services.iter().take(1100).cloned().collect(),
        }
    }
}

/// What is known about one probe right now.
pub struct Observation {
    pub id: Uuid,
    pub name: String,
    pub last_seen: Option<DateTime<Utc>>,
    /// (what, shown as, value in the target's unit)
    pub readings: Vec<(Target, String, f64)>,
    /// Running process names; empty means unknown.
    pub processes: Vec<String>,
    /// Services and containers, for the same kind of watch.
    pub services: Vec<ServiceInfo>,
    /// Under maintenance: nothing is judged or said.
    pub silenced: bool,
}

/// What the latest run of one check found.
pub struct CheckObservation {
    pub id: Uuid,
    pub name: String,
    /// A job that pings us, not something we call.
    pub job: bool,
    pub result: crate::checks::CheckResult,
}

/// Failures in a row before a check counts as down.
const DOWN_AFTER: u32 = 2;
const CERT_WARN_DAYS: i64 = 14;
const CERT_CRITICAL_DAYS: i64 = 3;

/// One thing that happened: a line in a mail and an entry in the webhook.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    #[serde(skip)]
    pub to: Vec<String>,
    /// False when recoveries are not mailed. The webhook always gets them,
    /// or the receiver could never close its alarm.
    #[serde(skip)]
    pub mail: bool,
    #[serde(rename = "message")]
    pub line: String,
    /// The same from open to cleared, so a receiver can match the two.
    #[serde(rename = "ref")]
    pub reference: String,
    pub server_id: Uuid,
    pub server: String,
    /// Stable per server: "cpu", "disk:/", "process:nginx", "offline" and so on.
    pub alarm: String,
    /// "critical", "warning" or "ok".
    pub status: &'static str,
    pub reminder: bool,
    pub value: Option<f64>,
    pub limit: Option<f64>,
    pub time: DateTime<Utc>,
}

/// Has a value been above a limit (or back below it) for long enough?
#[derive(Default)]
struct Latch {
    active: bool,
    /// Since when the value has disagreed with `active`.
    since: Option<DateTime<Utc>>,
}

impl Latch {
    fn update(&mut self, above: bool, now: DateTime<Utc>, after_secs: i64) {
        if above == self.active {
            self.since = None;
        } else if (now - *self.since.get_or_insert(now)).num_seconds() >= after_secs {
            self.active = above;
            self.since = None;
        }
    }
}

const OK: u8 = 0;
const WARNING: u8 = 1;
const CRITICAL: u8 = 2;

fn status(level: u8) -> &'static str {
    match level {
        CRITICAL => "critical",
        WARNING => "warning",
        _ => "ok",
    }
}

fn alarm_key(target: &Target) -> String {
    match target {
        Target::Cpu => "cpu".into(),
        Target::Memory => "memory".into(),
        Target::Disk => "disk".into(),
        Target::Offline => "offline".into(),
        Target::Swap => "swap".into(),
        Target::Load => "load".into(),
        Target::NetworkDown => "network_down".into(),
        Target::NetworkUp => "network_up".into(),
        Target::Temperature => "temperature".into(),
        Target::DiskFull => "disk_full".into(),
        Target::MountFull(m) => format!("disk_full:{m}"),
        Target::Mount(m) => format!("disk:{m}"),
        Target::Process(p) if p.starts_with("service:") || p.starts_with("docker:") => p.clone(),
        Target::Process(p) => format!("process:{p}"),
    }
}

#[derive(Default)]
struct Condition {
    warning: Latch,
    critical: Latch,
    /// The key events carry, to tell which alarms are still open.
    alarm: String,
    /// The level last reported, and when.
    level: u8,
    reported: Option<DateTime<Utc>>,
}

impl Condition {
    /// As if `level` had just been reported.
    fn seed(&mut self, level: u8, now: DateTime<Utc>) {
        self.level = level;
        self.reported = Some(now);
        self.critical.active = level == CRITICAL;
        self.warning.active = true;
    }

    /// The new level and whether it is a reminder, if there is something to say.
    fn settle(&mut self, level: u8, now: DateTime<Utc>, remind_after: i64) -> Option<bool> {
        let remind = level != OK
            && level == self.level
            && remind_after > 0
            && self.reported.is_some_and(|t| (now - t).num_seconds() >= remind_after);
        if level == self.level && !remind {
            return None;
        }
        self.level = level;
        self.reported = Some(now);
        Some(remind)
    }
}

#[derive(Default)]
struct ProbeState {
    offline: Condition,
    conditions: HashMap<String, Condition>,
}

/// How a watched name is called in messages.
fn watch_label(name: &str) -> String {
    match name.split_once(':') {
        Some(("service", unit)) => format!("service {unit}"),
        Some(("docker", container)) => format!("container {container}"),
        _ => format!("process {name}"),
    }
}

/// The reverse of `watch_label`; `None` for labels that are not watches.
fn watch_of(label: &str) -> Option<&str> {
    label
        .strip_prefix("process ")
        .or_else(|| label.strip_prefix("watch "))
}

/// `None` when the probe could not tell.
fn is_running(name: &str, o: &Observation) -> Option<bool> {
    if let Some(kind) = ["service:", "docker:"].into_iter().find(|k| name.starts_with(k)) {
        let listed = o.services.iter().any(|s| s.name == kind);
        let wanted = name.strip_suffix(".service").unwrap_or(name);
        return listed.then(|| o.services.iter().any(|s| s.name == wanted && s.up));
    }
    // Linux cuts process names at 15 bytes.
    (!o.processes.is_empty()).then(|| {
        o.processes
            .iter()
            .any(|p| p == name || (p.len() == 15 && name.as_bytes().starts_with(p.as_bytes())))
    })
}

fn level_word(level: u8) -> &'static str {
    match level {
        CRITICAL => "ALARM",
        WARNING => "WARNING",
        _ => "OK",
    }
}

fn worded(settings: &AlertSettings, remind: bool, key: &str, values: &[(&str, &str)]) -> String {
    let message = settings.render(key, values);
    if remind {
        settings.render("reminder", &[("message", &message)])
    } else {
        message
    }
}

/// An alarm that has not recovered.
#[derive(Debug, Clone, Serialize)]
pub struct Active {
    pub server_id: Uuid,
    pub server: String,
    pub alarm: String,
    pub status: &'static str,
    pub message: String,
    pub since: DateTime<Utc>,
    #[serde(rename = "ref")]
    pub reference: String,
    /// Set once someone has taken it: no more reminders.
    pub acked_by: Option<String>,
}

/// The open alarms, also saved in the database so a restart keeps them.
#[derive(Default)]
pub struct Alarms(HashMap<(Uuid, String), Active>);

impl Alarms {
    /// Gives every event its alarm's ref. Returns the alarms that are gone.
    fn update(&mut self, events: &mut [Event], open: &HashSet<(Uuid, String)>) -> Vec<(Uuid, String)> {
        for e in events.iter_mut() {
            let key = (e.server_id, e.alarm.clone());
            let known = self.0.get(&key);
            e.reference = known.map_or_else(new_ref, |a| a.reference.clone());
            if e.reminder {
                continue;
            }
            let since = known.map_or(e.time, |a| a.since);
            // A new event means things changed, so it has to be taken again.
            self.0.insert(key, Active {
                server_id: e.server_id,
                server: e.server.clone(),
                alarm: e.alarm.clone(),
                status: e.status,
                message: e.line.clone(),
                since,
                reference: e.reference.clone(),
                acked_by: None,
            });
        }
        let gone: Vec<_> = self.0.keys().filter(|key| !open.contains(*key)).cloned().collect();
        for key in &gone {
            self.0.remove(key);
        }
        gone
    }

    pub fn restore(&mut self, saved: Vec<Active>) {
        self.0 = saved.into_iter().map(|a| ((a.server_id, a.alarm.clone()), a)).collect();
    }

    fn get(&self, server_id: Uuid, alarm: &str) -> Option<&Active> {
        self.0.get(&(server_id, alarm.to_string()))
    }

    fn is_acked(&self, e: &Event) -> bool {
        self.0.get(&(e.server_id, e.alarm.clone())).is_some_and(|a| a.acked_by.is_some())
    }

    /// Oldest first.
    pub fn list(&self) -> Vec<Active> {
        let mut all: Vec<Active> = self.0.values().cloned().collect();
        all.sort_by(|a, b| (a.since, &a.message).cmp(&(b.since, &b.message)));
        all
    }

    /// The history entry to write, or `None` if it is not open or already taken.
    pub fn ack(&mut self, server_id: Uuid, alarm: &str, user: &str) -> Option<Event> {
        let a = self.0.get_mut(&(server_id, alarm.to_string()))?;
        if a.acked_by.is_some() {
            return None;
        }
        a.acked_by = Some(user.to_string());
        Some(Event {
            to: Vec::new(),
            mail: false,
            line: format!("acknowledged by {user}: {}", a.message),
            reference: a.reference.clone(),
            server_id,
            server: a.server.clone(),
            alarm: a.alarm.clone(),
            status: a.status,
            reminder: false,
            value: None,
            limit: None,
            time: Utc::now(),
        })
    }
}

fn new_ref() -> String {
    format!("SH-{}", &Uuid::new_v4().simple().to_string()[..8])
}

/// Turns observations into the lines worth mailing.
pub struct Engine {
    /// Silence before this is our own downtime, not the probe's.
    started: DateTime<Utc>,
    probes: HashMap<Uuid, ProbeState>,
    /// (down, certificate) per check.
    checks: HashMap<Uuid, (Condition, Condition)>,
    /// Levels of alarms saved before a restart, until their condition is seen again.
    restored: HashMap<(Uuid, String), u8>,
}

impl Engine {
    pub fn new(started: DateTime<Utc>) -> Self {
        Self { started, probes: HashMap::new(), checks: HashMap::new(), restored: HashMap::new() }
    }

    /// Carries on from before a restart: nothing is raised twice, and what has
    /// cleared meanwhile is still reported as cleared.
    pub fn restore(&mut self, saved: &[Active]) {
        for a in saved {
            let level = if a.status == status(CRITICAL) { CRITICAL } else { WARNING };
            self.restored.insert((a.server_id, a.alarm.clone()), level);
        }
    }

    /// (server or check, alarm) for everything that is wrong right now.
    pub fn open_alarms(&self) -> HashSet<(Uuid, String)> {
        let mut open: HashSet<(Uuid, String)> = self.restored.keys().cloned().collect();
        for (id, probe) in &self.probes {
            if probe.offline.level != OK {
                open.insert((*id, "offline".to_string()));
            }
            let wrong = probe.conditions.values().filter(|c| c.level != OK);
            open.extend(wrong.map(|c| (*id, c.alarm.clone())));
        }
        for (id, (down, cert)) in &self.checks {
            for (c, alarm) in [(down, "check:down"), (cert, "check:cert")] {
                if c.level != OK {
                    open.insert((*id, alarm.to_string()));
                }
            }
        }
        open
    }

    pub fn tick_checks(
        &mut self,
        now: DateTime<Utc>,
        settings: &AlertSettings,
        observations: &[CheckObservation],
    ) -> Vec<Event> {
        let mut events = Vec::new();
        let remind_after = settings.mail.remind_after_secs;
        self.checks.retain(|id, _| observations.iter().any(|o| o.id == *id));
        self.restored.retain(|(id, alarm), _| {
            !alarm.starts_with("check:") || observations.iter().any(|o| o.id == *id)
        });
        for o in observations {
            let restored = &mut self.restored;
            let (down, cert) = self.checks.entry(o.id).or_default();
            for (c, alarm) in [(&mut *down, "check:down"), (&mut *cert, "check:cert")] {
                if let Some(level) = restored.remove(&(o.id, alarm.to_string())) {
                    c.seed(level, now);
                }
            }
            let mut settle = |c: &mut Condition, level: u8, alarm: &str, key: &str, detail: &str, days: &str| {
                let before = c.level;
                let Some(remind) = c.settle(level, now, remind_after) else { return };
                let values = [
                    ("level", level_word(level)),
                    ("server", o.name.as_str()),
                    ("detail", detail),
                    ("days", days),
                ];
                events.push(Event {
                    to: settings.recipients(None).to_vec(),
                    mail: level >= before || settings.mail.send_ok,
                    line: worded(settings, remind, key, &values),
                    reference: String::new(),
                    server_id: o.id,
                    server: o.name.clone(),
                    alarm: alarm.into(),
                    status: status(level),
                    reminder: remind,
                    value: None,
                    limit: None,
                    time: now,
                })
            };
            let r = &o.result;
            if r.failures >= DOWN_AFTER {
                let key = if o.job { "job_late" } else { "check_down" };
                settle(down, CRITICAL, "check:down", key, &r.detail, "");
            } else if r.ok {
                let key = if o.job { "job_ping" } else { "check_up" };
                settle(down, OK, "check:down", key, "", "");
            }
            if let Some(days) = r.cert_days {
                let level = if days <= CERT_CRITICAL_DAYS {
                    CRITICAL
                } else if days < CERT_WARN_DAYS {
                    WARNING
                } else {
                    OK
                };
                let key = if level == OK { "cert_renewed" } else { "cert_expiring" };
                settle(cert, level, "check:cert", key, "", &days.to_string());
            }
        }
        events
    }

    pub fn tick(
        &mut self,
        now: DateTime<Utc>,
        settings: &AlertSettings,
        observations: &[Observation],
    ) -> Vec<Event> {
        let mut events = Vec::new();
        let remind_after = settings.mail.remind_after_secs;
        self.probes.retain(|id, _| observations.iter().any(|o| o.id == *id));
        self.restored.retain(|(id, alarm), _| {
            alarm.starts_with("check:") || observations.iter().any(|o| o.id == *id)
        });
        for o in observations {
            // A probe that has never reported is not broken, just not installed.
            let Some(last_seen) = o.last_seen else { continue };
            let state = self.probes.entry(o.id).or_default();
            if o.silenced {
                // What is still wrong afterwards is timed again from then.
                for c in state.conditions.values_mut() {
                    c.warning.since = None;
                    c.critical.since = None;
                }
                continue;
            }
            let fresh = (now - last_seen).num_seconds() <= OFFLINE_THRESHOLD_SECS;
            let to = settings.recipients(Some(o.id));
            let mut say = |target: &Target, level: u8, reminder, mail, numbers: (Option<f64>, Option<f64>), line: String| {
                events.push(Event {
                    to: to.to_vec(),
                    mail,
                    line,
                    reference: String::new(),
                    server_id: o.id,
                    server: o.name.clone(),
                    alarm: alarm_key(target),
                    status: status(level),
                    reminder,
                    value: numbers.0,
                    limit: numbers.1,
                    time: now,
                })
            };

            if let Some(level) = self.restored.remove(&(o.id, "offline".to_string())) {
                state.offline.seed(level, now);
            }
            let offline = settings.rule(Some(o.id), &Target::Offline);
            if !offline.enabled {
                state.offline = Condition::default();
            } else {
                let silent = (now - last_seen.max(self.started)).num_seconds() > offline.after_secs;
                let level = if silent {
                    CRITICAL
                } else if fresh {
                    OK
                } else {
                    state.offline.level
                };
                if let Some(remind) = state.offline.settle(level, now, remind_after) {
                    let key = if level == CRITICAL { "offline" } else { "online" };
                    let values = [("level", level_word(level)), ("server", o.name.as_str())];
                    let line = worded(settings, remind, key, &values);
                    let mail = level == CRITICAL || settings.mail.send_ok;
                    say(&Target::Offline, level, remind, mail, (None, None), line);
                }
            }

            if !fresh {
                // Old readings say nothing about now.
                for c in state.conditions.values_mut() {
                    c.warning.since = None;
                    c.critical.since = None;
                }
                continue;
            }

            let mut readings = o.readings.clone();
            let watched = settings.servers.get(&o.id).map(|s| &s.processes);
            for name in watched.into_iter().flat_map(|w| w.keys()) {
                if let Some(running) = is_running(name, o) {
                    let missing = if running { 0.0 } else { 1.0 };
                    let key = if name.contains(':') { "watch" } else { "process" };
                    readings.push((Target::Process(name.clone()), format!("{key} {name}"), missing));
                }
            }
            // Forget watches that were removed.
            self.restored.retain(|(id, alarm), _| {
                let name = match alarm.strip_prefix("process:") {
                    Some(name) => name,
                    None if alarm.starts_with("service:") || alarm.starts_with("docker:") => alarm,
                    None => return true,
                };
                *id != o.id || watched.is_some_and(|w| w.contains_key(name))
            });
            state.conditions.retain(|label, _| {
                watch_of(label).map_or(true, |n| watched.is_some_and(|w| w.contains_key(n)))
            });

            for (target, label, value) in &readings {
                let rule = settings.rule(Some(o.id), target);
                if !rule.enabled {
                    // Switched off: forget it, without claiming it recovered.
                    state.conditions.remove(label);
                    self.restored.remove(&(o.id, alarm_key(target)));
                    continue;
                }
                let c = state.conditions.entry(label.clone()).or_default();
                c.alarm = alarm_key(target);
                let forecast = matches!(target, Target::MountFull(_));
                if let Some(level) = self.restored.remove(&(o.id, c.alarm.clone())) {
                    c.seed(level, now);
                    // A disk forecast trips its one limit but is only a warning.
                    c.critical.active = level == CRITICAL || forecast;
                    c.warning.active = !forecast;
                }
                let process = matches!(target, Target::Process(_));
                let limit = if process { 1.0 } else { rule.limit };
                // Days left is the one reading where less is worse.
                let over = if forecast { *value <= limit } else { *value >= limit };
                c.critical.update(over, now, rule.after_secs);
                match rule.warn {
                    Some(warn) => c.warning.update(*value >= warn, now, rule.after_secs),
                    None => c.warning = Latch::default(),
                }
                let level = if c.critical.active {
                    if forecast { WARNING } else { CRITICAL }
                } else if c.warning.active {
                    WARNING
                } else {
                    OK
                };
                let before = c.level;
                let Some(remind) = c.settle(level, now, remind_after) else { continue };
                let mail = level >= before || settings.mail.send_ok;
                let crossed = match level {
                    CRITICAL if !process => Some(rule.limit),
                    WARNING if forecast => Some(rule.limit),
                    WARNING => rule.warn,
                    _ => None,
                };
                let (key, name, unit) = match target {
                    Target::MountFull(_) => {
                        let key = if level == OK { "disk_full_ok" } else { "disk_full" };
                        (key, label.trim_end_matches(" forecast").to_string(), String::new())
                    }
                    Target::Process(p) => {
                        let key = if level == OK { "running" } else { "stopped" };
                        (key, watch_label(p), String::new())
                    }
                    _ => {
                        let unit = match target.unit() {
                            "%" => "%".to_string(),
                            other => format!(" {other}"),
                        };
                        let key = if crossed.is_some() { "above" } else { "below" };
                        (key, label.clone(), unit)
                    }
                };
                let shown = format!("{value:.0}");
                let limit_shown = crossed.map(|l| format!("{l:.0}")).unwrap_or_default();
                let values = [
                    ("level", level_word(level)),
                    ("server", o.name.as_str()),
                    ("name", name.as_str()),
                    ("value", shown.as_str()),
                    ("limit", limit_shown.as_str()),
                    ("unit", unit.as_str()),
                ];
                let numbers = ((!process).then_some(*value), crossed);
                let line = worded(settings, remind, key, &values);
                say(target, level, remind, mail, numbers, line);
            }
        }
        events
    }
}

fn readings(s: &Snapshot, live: Option<&Live>) -> Vec<(Target, String, f64)> {
    let pct = |used: u64, total: u64| if total == 0 { 0.0 } else { used as f64 / total as f64 * 100.0 };
    let m = &s.memory;
    let mut out = vec![
        (Target::Cpu, "cpu".to_string(), s.cpu.global_usage_pct as f64),
        (Target::Memory, "memory".to_string(), pct(m.used_bytes, m.total_bytes)),
    ];
    if m.swap_total_bytes > 0 {
        out.push((Target::Swap, "swap".to_string(), pct(m.swap_used_bytes, m.swap_total_bytes)));
    }
    if s.cpu.core_count > 0 {
        let load = s.load_average.five / s.cpu.core_count as f64 * 100.0;
        out.push((Target::Load, "load".to_string(), load));
    }
    if let Some((down, up)) = live.and_then(|l| l.bytes_per_sec) {
        out.push((Target::NetworkDown, "download".to_string(), down / 1_000_000.0));
        out.push((Target::NetworkUp, "upload".to_string(), up / 1_000_000.0));
    }
    let hottest = s.temperatures.iter().map(|t| t.celsius as f64).reduce(f64::max);
    if let Some(celsius) = hottest {
        out.push((Target::Temperature, "temperature".to_string(), celsius));
    }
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

/// Less than this between the two snapshots says too little about the trend.
const FORECAST_MIN_SECS: i64 = 6 * 3600;
/// What "not filling up" is shown as.
const NEVER: f64 = 100_000.0;

/// Days until each disk is full, going by how it grew since `then`.
fn forecasts(then: &Snapshot, now: &Snapshot) -> Vec<(Target, String, f64)> {
    let secs = (now.timestamp - then.timestamp).num_seconds();
    if secs < FORECAST_MIN_SECS {
        return Vec::new();
    }
    let used = |d: &shawk_common::DiskInfo| d.total_bytes.saturating_sub(d.available_bytes);
    now.disks
        .iter()
        .filter(|d| !d.is_removable)
        .filter_map(|d| {
            let before = then.disks.iter().find(|b| b.mount_point == d.mount_point)?;
            let grown = used(d) as f64 - used(before) as f64;
            let days = if grown <= 0.0 {
                NEVER
            } else {
                (d.available_bytes as f64 / (grown / secs as f64 * 86_400.0)).min(NEVER)
            };
            let label = format!("disk {}", d.mount_point);
            Some((Target::MountFull(d.mount_point.clone()), format!("{label} forecast"), days))
        })
        .collect()
}

fn subject(settings: &AlertSettings, lines: &[String]) -> String {
    let summary = match lines {
        [one] => settings.render("subject", &[("message", one)]),
        _ => settings.render("subject_many", &[("count", &lines.len().to_string())]),
    };
    // Probe names and mount points are free text; the mailer rejects control characters.
    summary.chars().filter(|c| !c.is_control()).collect()
}

#[derive(Clone)]
pub struct Mailer {
    url: String,
    key: String,
    to: Vec<String>,
    from: Option<String>,
}

impl Mailer {
    /// `to` empty means the configured ALERT_TO.
    async fn send(
        &self,
        http: &reqwest::Client,
        to: &[String],
        subject: String,
        lines: &[String],
    ) -> anyhow::Result<()> {
        let mut body = serde_json::json!({
            "to": if to.is_empty() { &self.to[..] } else { to },
            "subject": subject,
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

#[derive(Clone)]
pub struct Webhook {
    url: reqwest::Url,
    token: Option<String>,
}

impl Webhook {
    async fn send(&self, http: &reqwest::Client, events: &[impl Serialize]) -> anyhow::Result<()> {
        let body = serde_json::json!({ "source": "syshawk", "events": events });
        let mut req = http.post(self.url.clone()).json(&body);
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }
        // The address may hold a secret, so it stays out of the log.
        let res = req.send().await.map_err(reqwest::Error::without_url)?;
        if !res.status().is_success() {
            anyhow::bail!("webhook answered {}", res.status());
        }
        Ok(())
    }
}

/// Where to post. `None` means no webhook.
pub fn webhook(env: impl Fn(&str) -> Option<String>) -> anyhow::Result<Option<Webhook>> {
    let Some(url) = setting(&env, "ALERT_WEBHOOK_URL") else { return Ok(None) };
    let url: reqwest::Url = url.parse().map_err(|_| anyhow::anyhow!("ALERT_WEBHOOK_URL is not a URL"))?;
    anyhow::ensure!(matches!(url.scheme(), "http" | "https"), "ALERT_WEBHOOK_URL must be http(s)");
    Ok(Some(Webhook { url, token: setting(&env, "ALERT_WEBHOOK_TOKEN") }))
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

async fn observe_checks(state: &AppState) -> sqlx::Result<Vec<CheckObservation>> {
    let all = crate::checks::list(&state.pool).await?;
    let results = state.check_results.read().unwrap();
    Ok(all
        .into_iter()
        .filter_map(|c| {
            let result = results.get(&c.id)?.clone();
            Some(CheckObservation { id: c.id, job: c.kind == "job", name: c.name, result })
        })
        .collect())
}

async fn observe(state: &AppState) -> sqlx::Result<Vec<Observation>> {
    let mut out = Vec::new();
    let silences = db::silences(&state.pool).await?;
    for row in db::list_probes(&state.pool).await? {
        let latest = db::latest_snapshot(&state.pool, row.id).await?;
        let live = state.live.read().unwrap().get(&row.id).cloned();
        let latest = latest.and_then(|r| r.into_snapshot().ok());
        let mut values = Vec::new();
        if let Some(now) = &latest {
            values = readings(now, live.as_ref());
            let since = now.timestamp - chrono::Duration::hours(24);
            if let Some(then) = db::first_snapshot_since(&state.pool, row.id, since).await? {
                if let Ok(then) = then.into_snapshot() {
                    values.extend(forecasts(&then, now));
                }
            }
        }
        out.push(Observation {
            id: row.id,
            name: row.name,
            last_seen: row.last_seen,
            readings: values,
            processes: live.as_ref().map(|l| l.processes.clone()).unwrap_or_default(),
            services: live.map(|l| l.services).unwrap_or_default(),
            silenced: silences.contains_key(&row.id) || in_maintenance(state, Some(row.id)),
        });
    }
    Ok(out)
}

fn in_maintenance(state: &AppState, server: Option<Uuid>) -> bool {
    let now = Utc::now().with_timezone(&state.timezone);
    let day = now.weekday().number_from_monday() as u8;
    let minute = (now.hour() * 60 + now.minute()) as u16;
    state.alert_settings.read().unwrap().in_maintenance(server, day, minute)
}

/// What a test message did on one channel.
#[derive(Serialize)]
pub struct Tested {
    pub channel: &'static str,
    /// `None` means it was accepted.
    pub error: Option<String>,
}

/// Sends a test message on every channel that is set up, even a switched off
/// one. The webhook gets status "ok", so no receiver opens an alarm for it.
pub async fn test(
    mailer: Option<&Mailer>,
    webhook: Option<&Webhook>,
    settings: &AlertSettings,
) -> Vec<Tested> {
    let http = http_client();
    let line = "Test message from syshawk".to_string();
    let mut out = Vec::new();
    if let Some(mailer) = mailer {
        let to = settings.recipients(None);
        let lines = [line.clone()];
        let sent = mailer.send(&http, to, subject(settings, &lines), &lines).await;
        out.push(Tested { channel: "mail", error: sent.err().map(|e| e.to_string()) });
    }
    if let Some(webhook) = webhook {
        let event = Event {
            to: Vec::new(),
            mail: false,
            line,
            reference: "SH-test".into(),
            server_id: Uuid::nil(),
            server: "syshawk".into(),
            alarm: "test".into(),
            status: status(OK),
            reminder: false,
            value: None,
            limit: None,
            time: Utc::now(),
        };
        let sent = webhook.send(&http, &[event]).await;
        out.push(Tested { channel: "webhook", error: sent.err().map(|e| e.to_string()) });
    }
    out
}

// No redirects: keys and alarms only go where they were configured to go.
fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("static client settings")
}

/// Sends one mail per group of recipients and keeps whatever could not be sent.
async fn flush_mail(
    mailer: &Mailer,
    http: &reqwest::Client,
    settings: &AlertSettings,
    queue: &mut Vec<Event>,
) {
    let mut failed = Vec::new();
    while let Some(to) = queue.first().map(|e| e.to.clone()) {
        let (group, rest): (Vec<_>, Vec<_>) = queue.drain(..).partition(|e| e.to == to);
        *queue = rest;
        let lines: Vec<String> = group.iter().map(|e| e.line.clone()).collect();
        match mailer.send(http, &to, subject(settings, &lines), &lines).await {
            Ok(()) => tracing::info!(events = lines.len(), "alarm mail queued"),
            Err(e) => {
                tracing::error!(error = %e, "could not send alarm mail, will retry");
                failed.extend(group);
            }
        }
    }
    *queue = failed;
}

/// Puts events on the channels that are set up and switched on. Switching one
/// off also drops what it was still waiting to send.
fn queue_up(
    events: Vec<Event>,
    settings: &AlertSettings,
    mails: Option<&mut Vec<Event>>,
    posts: Option<&mut Vec<Event>>,
) {
    if let Some(mails) = mails {
        if settings.mail.enabled {
            mails.extend(events.iter().filter(|e| e.mail).cloned());
        } else {
            mails.clear();
        }
    }
    if let Some(posts) = posts {
        if settings.webhook.enabled {
            posts.extend(events);
        } else {
            posts.clear();
        }
    }
}

fn trim<T>(queue: &mut Vec<T>) {
    queue.drain(..queue.len().saturating_sub(MAX_QUEUED));
}

pub async fn run(state: Arc<AppState>, mailer: Option<Mailer>, webhook: Option<Webhook>) {
    let http = http_client();
    let mut engine = Engine::new(Utc::now());
    engine.restore(&state.alarms.read().unwrap().list());
    // One queue each, so a broken mailer does not hold back the webhook.
    let (mut mails, mut posts) = (Vec::new(), Vec::new());
    let mut unsent: Vec<serde_json::Value> = match db::load_webhook_queue(&state.pool).await {
        Ok(saved) => saved,
        Err(e) => {
            tracing::error!(error = %e, "could not read the unsent webhook events");
            Vec::new()
        }
    };
    let mut interval = tokio::time::interval(Duration::from_secs(10));
    let mut ticks: u64 = 0;
    loop {
        interval.tick().await;
        // Once an hour.
        if ticks % 360 == 0 {
            let before = Utc::now() - chrono::Duration::days(HISTORY_DAYS);
            if let Err(e) = db::delete_alarms_before(&state.pool, before).await {
                tracing::error!(error = %e, "could not trim the alarm history");
            }
        }
        ticks += 1;
        match tokio::try_join!(observe(&state), observe_checks(&state)) {
            Ok((obs, checks)) => {
                let settings = state.alert_settings.read().unwrap().clone();
                let mut events = engine.tick(Utc::now(), &settings, &obs);
                if !in_maintenance(&state, None) {
                    events.extend(engine.tick_checks(Utc::now(), &settings, &checks));
                }
                let gone = state.alarms.write().unwrap().update(&mut events, &engine.open_alarms());
                save_open(&state, &events, gone).await;
                events.retain(|e| !(e.reminder && state.alarms.read().unwrap().is_acked(e)));
                for event in events.iter().filter(|e| !e.reminder) {
                    if let Err(e) = db::record_alarm(&state.pool, event).await {
                        tracing::error!(error = %e, "could not record an alarm");
                    }
                }
                queue_up(
                    events,
                    &settings,
                    mailer.is_some().then_some(&mut mails),
                    webhook.is_some().then_some(&mut posts),
                );
            }
            Err(e) => tracing::error!(error = %e, "alarm check failed"),
        }
        trim(&mut mails);
        let mut changed = !posts.is_empty();
        unsent.extend(posts.drain(..).filter_map(|e: Event| serde_json::to_value(e).ok()));
        trim(&mut unsent);
        if let Some(mailer) = &mailer {
            let settings = state.alert_settings.read().unwrap().clone();
            flush_mail(mailer, &http, &settings, &mut mails).await;
        }
        if let Some(webhook) = &webhook {
            // Saved before sending: a restart in between sends twice rather than never.
            if changed {
                save_queue(&state, &unsent).await;
                changed = false;
            }
            if !unsent.is_empty() {
                match webhook.send(&http, &unsent).await {
                    Ok(()) => {
                        unsent.clear();
                        changed = true;
                    }
                    Err(e) => tracing::error!(error = %e, "could not post alarms, will retry"),
                }
            }
            if changed {
                save_queue(&state, &unsent).await;
            }
        }
    }
}

async fn save_queue(state: &AppState, events: &[serde_json::Value]) {
    if let Err(e) = db::save_webhook_queue(&state.pool, events).await {
        tracing::error!(error = %e, "could not save the unsent webhook events");
    }
}

async fn save_open(state: &AppState, events: &[Event], gone: Vec<(Uuid, String)>) {
    for e in events.iter().filter(|e| !e.reminder) {
        let active = state.alarms.read().unwrap().get(e.server_id, &e.alarm).cloned();
        if let Some(active) = active {
            if let Err(e) = db::save_open_alarm(&state.pool, &active).await {
                tracing::error!(error = %e, "could not save an open alarm");
            }
        }
    }
    for (server_id, alarm) in gone {
        if let Err(e) = db::delete_open_alarm(&state.pool, server_id, &alarm).await {
            tracing::error!(error = %e, "could not remove a cleared alarm");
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
            self.0.tick(now, &self.1, o).into_iter().filter(|e| e.mail).map(|e| e.line).collect()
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
            processes: Vec::new(),
            services: Vec::new(),
            silenced: false,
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
        assert_eq!(fired, ["ALARM tellus: cpu 95% (limit 90%)"]);
        assert!(e.tick(at(600), &[obs(600, 95.0, 10.0)]).is_empty());
        assert!(e.tick(at(610), &[obs(610, 50.0, 10.0)]).is_empty(), "must stay low first");
        assert_eq!(e.tick(at(910), &[obs(910, 50.0, 10.0)]), ["OK tellus: cpu 50%"]);
    }

    #[test]
    fn offline_and_back_again() {
        let mut e = Harness::new(0);
        assert!(e.tick(at(100), &[obs(0, 1.0, 1.0)]).is_empty());
        assert_eq!(e.tick(at(121), &[obs(0, 1.0, 1.0)]), ["ALARM tellus: offline"]);
        assert!(e.tick(at(200), &[obs(0, 1.0, 1.0)]).is_empty());
        assert_eq!(e.tick(at(210), &[obs(209, 1.0, 1.0)]), ["OK tellus: back online"]);
    }

    #[test]
    fn a_server_restart_does_not_report_every_probe_offline() {
        let mut e = Harness::new(10_000);
        assert!(e.tick(at(10_005), &[obs(0, 1.0, 1.0)]).is_empty());
        assert_eq!(e.tick(at(10_121), &[obs(0, 1.0, 1.0)]), ["ALARM tellus: offline"]);
    }

    #[test]
    fn old_readings_from_an_offline_probe_raise_nothing_else() {
        let mut e = Harness::new(0);
        e.tick(at(0), &[obs(0, 99.0, 99.0)]);
        assert_eq!(e.tick(at(600), &[obs(0, 99.0, 99.0)]), ["ALARM tellus: offline"]);
    }

    #[test]
    fn each_server_and_disk_can_have_its_own_rule() {
        let id = Uuid::from_u128(1);
        let mut e = Harness::new(0);
        e.1.set(Some(id), &Target::Cpu, Rule::off(90.0, 0));
        e.1.set(Some(id), &Target::Mount("/".into()), Rule::new(50.0, 0));
        assert_eq!(e.tick(at(0), &[obs(0, 99.0, 60.0)]), ["ALARM tellus: disk / 60% (limit 50%)"]);
        assert!(e.tick(at(10), &[obs(10, 99.0, 60.0)]).is_empty(), "cpu alarm is off");
    }

    #[test]
    fn a_silenced_server_says_nothing_until_the_silence_ends() {
        let mut e = Harness::new(0);
        e.1.defaults.cpu.after_secs = 0;
        let quiet = |t| Observation { silenced: true, ..obs(t, 99.0, 1.0) };
        assert!(e.tick(at(0), &[quiet(0)]).is_empty());
        assert!(e.tick(at(1000), &[quiet(0)]).is_empty(), "offline is silenced too");
        assert_eq!(e.tick(at(1010), &[obs(1010, 99.0, 1.0)]), ["ALARM tellus: cpu 99% (limit 90%)"]);
    }

    #[test]
    fn switched_off_offline_alarm_stays_quiet() {
        let mut e = Harness::new(0);
        e.1.defaults.offline.enabled = false;
        assert!(e.tick(at(1000), &[obs(0, 1.0, 1.0)]).is_empty());
    }

    #[test]
    fn warns_then_escalates_and_steps_back_down() {
        let mut e = Harness::new(0);
        e.1.defaults.cpu = Rule { warn: Some(70.0), ..Rule::new(90.0, 0) };
        assert_eq!(e.tick(at(0), &[obs(0, 75.0, 1.0)]), ["WARNING tellus: cpu 75% (limit 70%)"]);
        assert_eq!(e.tick(at(10), &[obs(10, 95.0, 1.0)]), ["ALARM tellus: cpu 95% (limit 90%)"]);
        assert_eq!(e.tick(at(20), &[obs(20, 75.0, 1.0)]), ["WARNING tellus: cpu 75% (limit 70%)"]);
        assert_eq!(e.tick(at(30), &[obs(30, 10.0, 1.0)]), ["OK tellus: cpu 10%"]);
    }

    #[test]
    fn reminds_while_active_and_can_skip_ok_mails() {
        let mut e = Harness::new(0);
        e.1.defaults.cpu.after_secs = 0;
        e.1.mail.remind_after_secs = 600;
        e.1.mail.send_ok = false;
        assert_eq!(e.tick(at(0), &[obs(0, 95.0, 1.0)]).len(), 1);
        assert!(e.tick(at(599), &[obs(599, 95.0, 1.0)]).is_empty());
        assert_eq!(
            e.tick(at(600), &[obs(600, 95.0, 1.0)]),
            ["REMINDER ALARM tellus: cpu 95% (limit 90%)"]
        );
        assert!(e.tick(at(610), &[obs(610, 1.0, 1.0)]).is_empty());
    }

    #[test]
    fn a_watched_process_that_stops_is_an_alarm() {
        let id = Uuid::from_u128(1);
        let mut e = Harness::new(0);
        e.1.set(Some(id), &Target::Process("nginx".into()), Rule::new(0.0, 0));
        e.1.set(Some(id), &Target::Process("systemd-resolved".into()), Rule::new(0.0, 0));
        let with = |t, names: &[&str]| Observation {
            processes: names.iter().map(|n| n.to_string()).collect(),
            ..obs(t, 1.0, 1.0)
        };
        assert!(e.tick(at(0), &[with(0, &[])]).is_empty(), "unknown is not missing");
        assert!(e.tick(at(1), &[with(1, &["nginx", "systemd-resolve"])]).is_empty());
        assert_eq!(
            e.tick(at(10), &[with(10, &["systemd-resolve"])]),
            ["ALARM tellus: process nginx is not running"]
        );
        assert_eq!(
            e.tick(at(20), &[with(20, &["nginx", "systemd-resolve"])]),
            ["OK tellus: process nginx is running"]
        );
    }

    #[test]
    fn watched_services_and_containers_alarm_when_down() {
        let id = Uuid::from_u128(1);
        let mut e = Harness::new(0);
        for name in ["service:nginx.service", "docker:web"] {
            e.1.set(Some(id), &Target::Process(name.into()), Rule::new(0.0, 0));
        }
        let with = |t, services: &[(&str, bool)]| Observation {
            services: services
                .iter()
                .map(|(n, up)| ServiceInfo { name: n.to_string(), up: *up, state: String::new() })
                .collect(),
            ..obs(t, 1.0, 1.0)
        };
        assert!(e.tick(at(0), &[with(0, &[])]).is_empty(), "unknown is not down");
        let up = [("service:", true), ("service:nginx", true), ("docker:", true), ("docker:web", true)];
        assert!(e.tick(at(10), &[with(10, &up)]).is_empty());
        let down = [("service:", true), ("docker:", true), ("docker:web", false)];
        let mut lines = e.tick(at(20), &[with(20, &down)]);
        lines.sort();
        assert_eq!(
            lines,
            [
                "ALARM tellus: container web is not running",
                "ALARM tellus: service nginx.service is not running"
            ]
        );
    }

    #[test]
    fn a_check_alarms_after_two_failures_and_before_the_certificate_runs_out() {
        let mut e = Engine::new(at(0));
        let s = AlertSettings::default();
        let check = |failures: u32, cert_days| CheckObservation {
            job: false,
            id: Uuid::from_u128(7),
            name: "website".into(),
            result: crate::checks::CheckResult {
                ok: failures == 0,
                detail: "HTTP 500".into(),
                cert_days,
                failures,
                at: at(0),
            },
        };
        let mut lines = |t, o| -> Vec<String> {
            e.tick_checks(at(t), &s, &[o]).into_iter().map(|e| e.line).collect()
        };
        assert!(lines(0, check(0, Some(90))).is_empty());
        assert!(lines(60, check(1, Some(90))).is_empty());
        assert_eq!(lines(120, check(2, Some(90))), ["ALARM website: not responding (HTTP 500)"]);
        assert_eq!(lines(180, check(0, Some(90))), ["OK website: responding again"]);
        assert_eq!(lines(240, check(0, Some(10))), ["WARNING website: certificate expires in 10 days"]);
        assert_eq!(lines(300, check(0, Some(90))), ["OK website: certificate renewed"]);
    }

    #[test]
    fn own_texts_are_used_for_messages_and_subjects() {
        let mut e = Harness::new(0);
        e.1.defaults.cpu.after_secs = 0;
        e.1.mail.remind_after_secs = 600;
        e.1.set_text("above", "{server} is hot: {value}{unit}");
        e.1.set_text("reminder", "STILL: {message}");
        e.1.set_text("subject", "[ops] {message}");
        assert_eq!(e.tick(at(0), &[obs(0, 95.0, 1.0)]), ["tellus is hot: 95%"]);
        assert_eq!(e.tick(at(600), &[obs(600, 95.0, 1.0)]), ["STILL: tellus is hot: 95%"]);
        assert_eq!(subject(&e.1, &["x".into()]), "[ops] x");
        assert_eq!(subject(&e.1, &["x".into(), "y".into()]), "syshawk: 2 events");
    }

    #[test]
    fn a_filling_disk_is_forecast_and_warned_about() {
        let snap = |secs: i64, free: u64| -> Snapshot {
            serde_json::from_value(serde_json::json!({
                "hostname": "t", "timestamp": at(secs), "uptime_secs": 1,
                "cpu": {"global_usage_pct": 0.0, "per_core_usage_pct": [], "core_count": 1, "brand": ""},
                "memory": {"total_bytes": 1, "used_bytes": 0, "swap_total_bytes": 0, "swap_used_bytes": 0},
                "disks": [{"mount_point": "/", "name": "d", "total_bytes": 1000, "available_bytes": free, "file_system": "ext4", "is_removable": false}],
                "network": [], "processes": [], "load_average": {"one": 0.0, "five": 0.0, "fifteen": 0.0}
            }))
            .unwrap()
        };
        assert!(forecasts(&snap(0, 500), &snap(3600, 400)).is_empty(), "too short to tell");
        // 100 bytes in 12 hours with 400 left is two days.
        assert_eq!(forecasts(&snap(0, 500), &snap(43_200, 400))[0].2, 2.0);
        assert_eq!(forecasts(&snap(0, 400), &snap(43_200, 400))[0].2, NEVER);

        let mut e = Harness::new(0);
        e.1.defaults.disk_full.after_secs = 0;
        let with = |t: i64, days: f64| {
            let mut o = obs(t, 1.0, 1.0);
            o.readings = vec![(Target::MountFull("/".into()), "disk / forecast".into(), days)];
            o
        };
        assert_eq!(e.tick(at(0), &[with(0, 2.0)]), ["WARNING tellus: disk / is full in about 2 days"]);
        assert!(e.0.open_alarms().contains(&(Uuid::from_u128(1), "disk_full:/".into())) || e.0.open_alarms().len() == 1);
        assert_eq!(e.tick(at(10), &[with(10, NEVER)]), ["OK tellus: disk / is no longer filling up"]);
        assert!(e.0.open_alarms().is_empty());
    }

    #[test]
    fn an_acknowledged_alarm_is_not_repeated_until_it_changes() {
        let id = Uuid::from_u128(9);
        let event = |status| Event {
            to: vec![], mail: true, line: "x".into(), server_id: id, server: "s".into(), alarm: "cpu".into(),
            status, reminder: false, value: None, limit: None, time: at(0), reference: String::new(),
        };
        let open = HashSet::from([(id, "cpu".to_string())]);
        let mut alarms = Alarms::default();
        alarms.update(&mut [event("warning")], &open);
        assert_eq!(alarms.ack(id, "cpu", "jo").unwrap().line, "acknowledged by jo: x");
        assert!(alarms.ack(id, "cpu", "jo").is_none() && alarms.is_acked(&event("warning")));
        alarms.update(&mut [event("critical")], &open);
        assert!(!alarms.is_acked(&event("critical")));
        alarms.update(&mut [], &HashSet::new());
        assert!(alarms.list().is_empty() && alarms.ack(id, "cpu", "jo").is_none());
    }

    #[test]
    fn each_server_can_mail_someone_else() {
        let mut e = Engine::new(at(0));
        let mut s = AlertSettings::default();
        s.defaults.cpu.after_secs = 0;
        s.set_recipients(Some(Uuid::from_u128(1)), vec!["ops@example.com".into()]);
        let events = e.tick(at(0), &s, &[obs(0, 99.0, 1.0)]);
        assert_eq!(events[0].to, ["ops@example.com"]);
    }

    #[test]
    fn download_and_upload_are_measured_apart() {
        let interface = |name: &str, rx, tx| shawk_common::NetworkInfo {
            interface_name: name.into(),
            bytes_received_total: 0,
            bytes_transmitted_total: 0,
            bytes_received_delta: rx,
            bytes_transmitted_delta: tx,
        };
        let snapshot: Snapshot = serde_json::from_value(serde_json::json!({
            "hostname": "t", "timestamp": at(0), "uptime_secs": 1,
            "cpu": {"global_usage_pct": 0, "per_core_usage_pct": [], "core_count": 1, "brand": ""},
            "memory": {"total_bytes": 1, "used_bytes": 0, "swap_total_bytes": 0, "swap_used_bytes": 0},
            "disks": [], "network": [], "processes": [],
            "load_average": {"one": 0, "five": 0, "fifteen": 0},
        }))
        .unwrap();
        let snapshot = Snapshot {
            network: vec![interface("eth0", 20_000_000, 4_000_000), interface("lo", 9, 9)],
            ..snapshot
        };
        let first = Live::new(None, at(0), &snapshot);
        let second = Live::new(Some(&first), at(2), &snapshot);
        assert_eq!(second.bytes_per_sec, Some((10_000_000.0, 2_000_000.0)));
    }

    #[test]
    fn recoveries_reach_the_webhook_even_when_not_mailed() {
        let mut e = Engine::new(at(0));
        let mut s = AlertSettings::default();
        s.defaults.cpu.after_secs = 0;
        s.mail.send_ok = false;
        e.tick(at(0), &s, &[obs(0, 99.0, 1.0)]);
        let events = e.tick(at(10), &s, &[obs(10, 5.0, 1.0)]);
        assert_eq!((events[0].status, events[0].mail), ("ok", false));
    }

    #[test]
    fn a_switched_off_channel_gets_nothing() {
        let mut s = AlertSettings::default();
        s.defaults.cpu.after_secs = 0;
        let events = Engine::new(at(0)).tick(at(0), &s, &[obs(0, 99.0, 1.0)]);
        let (mut mails, mut posts) = (events.clone(), Vec::new());
        s.mail.enabled = false;
        queue_up(events.clone(), &s, Some(&mut mails), Some(&mut posts));
        assert_eq!((mails.len(), posts.len()), (0, 1));
        s.webhook.enabled = false;
        queue_up(events, &s, Some(&mut mails), Some(&mut posts));
        assert!(mails.is_empty() && posts.is_empty());
    }

    #[tokio::test]
    async fn posts_alarms_to_the_webhook() {
        use axum::{http::HeaderMap, routing::post, Json, Router};
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let app = Router::new().route(
            "/hook",
            post(move |h: HeaderMap, Json(body): Json<serde_json::Value>| async move {
                tx.send((h["authorization"].to_str().unwrap().to_string(), body)).await.unwrap();
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/hook", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let env = |k: &str| match k {
            "ALERT_WEBHOOK_URL" => Some(url.clone()),
            "ALERT_WEBHOOK_TOKEN" => Some("hemlig".into()),
            _ => None,
        };
        let mut s = AlertSettings::default();
        s.defaults.cpu.after_secs = 0;
        let events = Engine::new(at(0)).tick(at(0), &s, &[obs(0, 99.0, 1.0)]);
        webhook(env).unwrap().unwrap().send(&reqwest::Client::new(), &events).await.unwrap();

        let (auth, body) = rx.recv().await.unwrap();
        assert_eq!(auth, "Bearer hemlig");
        let event = &body["events"][0];
        assert_eq!(
            (&event["server"], &event["alarm"], &event["status"], &event["limit"]),
            (&"tellus".into(), &"cpu".into(), &"critical".into(), &90.0.into())
        );
        assert!(event.get("to").is_none(), "recipients stay here");
        assert!(webhook(|_| None).unwrap().is_none());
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
        mailer.send(&reqwest::Client::new(), &[], "syshawk: ALARM t: offline".into(), &["ALARM t: offline".into()]).await.unwrap();

        let (auth, body) = rx.recv().await.unwrap();
        assert_eq!(auth, "Bearer key");
        assert_eq!(body["to"], serde_json::json!(["a@example.com", "b@example.com"]));
        assert_eq!(body["subject"], "syshawk: ALARM t: offline");
        assert!(body.get("from").is_none(), "the mailer rejects unknown or empty senders");
    }

    #[test]
    fn subject_is_safe_and_summarises() {
        assert_eq!(subject(&AlertSettings::default(), &["ALARM a\r\nb: offline".into()]), "syshawk: ALARM ab: offline");
        assert_eq!(subject(&AlertSettings::default(), &["x".into(), "y".into()]), "syshawk: 2 events");
    }

    fn step(e: &mut Harness, alarms: &mut Alarms, now: i64, cpu: f64) -> Vec<Event> {
        let mut events = e.0.tick(at(now), &e.1, &[obs(now, cpu, 10.0)]);
        alarms.update(&mut events, &e.0.open_alarms());
        events
    }

    #[test]
    fn an_alarm_keeps_its_ref_until_it_clears() {
        let (mut e, mut alarms) = (Harness::new(0), Alarms::default());
        step(&mut e, &mut alarms, 0, 99.0);
        let raised = step(&mut e, &mut alarms, 400, 99.0);
        let reference = raised[0].reference.clone();
        assert!(reference.starts_with("SH-"));
        assert_eq!(alarms.list()[0].reference, reference);
        step(&mut e, &mut alarms, 500, 10.0);
        let cleared = step(&mut e, &mut alarms, 900, 10.0);
        assert_eq!((cleared[0].status, &cleared[0].reference), ("ok", &reference));
        assert!(alarms.list().is_empty());
        // The next incident is a new one.
        step(&mut e, &mut alarms, 1000, 99.0);
        assert_ne!(step(&mut e, &mut alarms, 1400, 99.0)[0].reference, reference);
    }

    #[test]
    fn an_open_alarm_survives_a_restart() {
        let (mut e, mut alarms) = (Harness::new(0), Alarms::default());
        step(&mut e, &mut alarms, 0, 99.0);
        step(&mut e, &mut alarms, 400, 99.0);
        let saved = alarms.list();

        let (mut e, mut alarms) = (Harness::new(1000), Alarms::default());
        e.0.restore(&saved);
        alarms.restore(saved.clone());
        assert!(step(&mut e, &mut alarms, 1000, 99.0).is_empty(), "not raised twice");
        assert_eq!(alarms.list()[0].reference, saved[0].reference);
        step(&mut e, &mut alarms, 1100, 10.0);
        let cleared = step(&mut e, &mut alarms, 1500, 10.0);
        assert_eq!((cleared[0].status, &cleared[0].reference), ("ok", &saved[0].reference));
    }
}
