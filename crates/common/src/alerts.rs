//! When to raise an alarm. Editable from the web and terminal dashboards.

use crate::OFFLINE_THRESHOLD_SECS;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

const MAX_SERVERS: usize = 1000;
const MAX_MOUNTS: usize = 64;
const MAX_PROCESSES: usize = 32;
const MAX_RECIPIENTS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub enabled: bool,
    /// The critical limit, in the target's unit. Unused for offline and processes.
    pub limit: f64,
    /// An earlier, milder limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn: Option<f64>,
    /// How long before mailing; for the offline rule, how long a silence.
    pub after_secs: i64,
}

impl Rule {
    pub const fn new(limit: f64, after_secs: i64) -> Self {
        Self { enabled: true, limit, warn: None, after_secs }
    }

    pub const fn off(limit: f64, after_secs: i64) -> Self {
        Self { enabled: false, limit, warn: None, after_secs }
    }
}

/// What a rule applies to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Cpu,
    Memory,
    /// Every disk without a rule of its own.
    Disk,
    Offline,
    Swap,
    /// Five minute load as a percentage of the core count.
    Load,
    /// Download, MB/s.
    NetworkDown,
    /// Upload, MB/s.
    NetworkUp,
    /// The hottest sensor, °C.
    Temperature,
    /// Days until a disk is full. Fires when at or below the limit.
    DiskFull,
    /// The forecast for one mount point; follows `DiskFull`.
    MountFull(String),
    /// One disk on one server, by mount point.
    Mount(String),
    /// A process that must be running on one server, by name.
    Process(String),
}

impl Target {
    /// The largest limit that makes sense; the smallest is always 1.
    pub fn max(&self) -> f64 {
        match self {
            Target::Load => 1000.0,
            Target::DiskFull | Target::MountFull(_) => 365.0,
            Target::Temperature => 120.0,
            Target::NetworkDown | Target::NetworkUp => 100_000.0,
            _ => 100.0,
        }
    }

    pub fn unit(&self) -> &'static str {
        match self {
            Target::NetworkDown | Target::NetworkUp => "MB/s",
            Target::Offline | Target::Process(_) => "",
            Target::Temperature => "°C",
            Target::DiskFull | Target::MountFull(_) => "days",
            _ => "%",
        }
    }

    pub fn has_limit(&self) -> bool {
        !self.unit().is_empty()
    }
}

/// The rules used by every server that has none of its own.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub cpu: Rule,
    pub memory: Rule,
    pub disk: Rule,
    pub offline: Rule,
    pub swap: Rule,
    pub load: Rule,
    pub network_down: Rule,
    pub network_up: Rule,
    pub temperature: Rule,
    /// The limit is in days, and it has no warning level.
    pub disk_full: Rule,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            cpu: Rule::new(90.0, 300),
            memory: Rule::new(90.0, 300),
            disk: Rule::new(90.0, 300),
            offline: Rule::new(0.0, 120),
            swap: Rule::off(50.0, 300),
            load: Rule::off(150.0, 300),
            network_down: Rule::off(100.0, 300),
            network_up: Rule::off(100.0, 300),
            temperature: Rule::off(80.0, 300),
            disk_full: Rule::new(7.0, 3600),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Overrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk: Option<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offline: Option<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swap: Option<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_down: Option<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_up: Option<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_full: Option<Rule>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mounts: BTreeMap<String, Rule>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub processes: BTreeMap<String, Rule>,
    /// Who gets this server's alarms; empty means the default recipients.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recipients: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MailSettings {
    /// Off keeps the settings but sends nothing.
    pub enabled: bool,
    /// Empty means the server's ALERT_TO.
    pub recipients: Vec<String>,
    /// Mail when something recovers or gets less severe.
    pub send_ok: bool,
    /// Mail again while an alarm is still active; 0 means never.
    pub remind_after_secs: i64,
}

impl Default for MailSettings {
    fn default() -> Self {
        Self { enabled: true, recipients: Vec::new(), send_ok: true, remind_after_secs: 0 }
    }
}

/// Every message the alarms can send: key, what it is, and the built-in wording.
/// `{level}` is ALARM, WARNING or OK.
pub const TEXTS: &[(&str, &str, &str)] = &[
    ("above", "Limit reached", "{level} {server}: {name} {value}{unit} (limit {limit}{unit})"),
    ("below", "Back below the limit", "{level} {server}: {name} {value}{unit}"),
    ("offline", "Server offline", "{level} {server}: offline"),
    ("online", "Server back", "{level} {server}: back online"),
    ("stopped", "Watched thing stopped", "{level} {server}: {name} is not running"),
    ("running", "Watched thing back", "{level} {server}: {name} is running"),
    ("disk_full", "Disk filling up", "{level} {server}: {name} is full in about {value} days"),
    ("disk_full_ok", "Disk no longer filling up", "{level} {server}: {name} is no longer filling up"),
    ("job_late", "Job did not report", "{level} {server}: no ping within {detail}"),
    ("job_ping", "Job reports again", "{level} {server}: ping received again"),
    ("check_down", "Check failing", "{level} {server}: not responding ({detail})"),
    ("check_up", "Check back", "{level} {server}: responding again"),
    ("cert_expiring", "Certificate expiring", "{level} {server}: certificate expires in {days} days"),
    ("cert_renewed", "Certificate renewed", "{level} {server}: certificate renewed"),
    ("reminder", "Reminder", "REMINDER {message}"),
    ("subject", "Mail subject, one event", "syshawk: {message}"),
    ("subject_many", "Mail subject, several", "syshawk: {count} events"),
];

const MAX_TEXT_LEN: usize = 200;
const MAX_WINDOWS: usize = 50;

/// A weekly recurring time when nothing is judged or said.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// `None` covers every server and the checks.
    pub server: Option<Uuid>,
    /// 1 is Monday, 7 is Sunday.
    pub days: Vec<u8>,
    /// Minutes after local midnight.
    pub start: u16,
    pub minutes: u16,
}

impl Window {
    fn is_valid(&self) -> bool {
        !self.days.is_empty()
            && self.days.len() <= 7
            && self.days.iter().all(|d| (1..=7).contains(d))
            && self.start < 1440
            && (1..=1440).contains(&self.minutes)
    }

    /// `day` is 1 to 7, `minute` is counted from midnight.
    fn covers(&self, day: u8, minute: u16) -> bool {
        let end = self.start + self.minutes;
        let yesterday = if day == 1 { 7 } else { day - 1 };
        (self.days.contains(&day) && minute >= self.start && minute < end)
            // Started the day before and runs past midnight.
            || (self.days.contains(&yesterday) && minute + 1440 < end)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AlertSettings {
    /// Own wording, by key in `TEXTS`. Missing keys use the built-in one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub texts: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub maintenance: Vec<Window>,
    pub defaults: Limits,
    #[serde(default)]
    pub servers: BTreeMap<Uuid, Overrides>,
    #[serde(default)]
    pub mail: MailSettings,
    #[serde(default)]
    pub webhook: WebhookSettings,
}

/// The address itself is only set on the server, in ALERT_WEBHOOK_URL.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WebhookSettings {
    pub enabled: bool,
}

impl Default for WebhookSettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl AlertSettings {
    /// Is `server` (`None` for the checks) in a maintenance window?
    pub fn in_maintenance(&self, server: Option<Uuid>, day: u8, minute: u16) -> bool {
        self.maintenance
            .iter()
            .any(|w| (w.server.is_none() || w.server == server) && w.covers(day, minute))
    }

    pub fn text(&self, key: &str) -> &str {
        match self.texts.get(key) {
            Some(own) => own,
            None => TEXTS.iter().find(|t| t.0 == key).map_or("", |t| t.2),
        }
    }

    /// An empty text, or the built-in one, goes back to the built-in wording.
    pub fn set_text(&mut self, key: &str, text: &str) {
        let text = text.trim();
        if text.is_empty() || TEXTS.iter().any(|t| t.0 == key && t.2 == text) {
            self.texts.remove(key);
        } else {
            self.texts.insert(key.to_string(), text.to_string());
        }
    }

    /// Fills in the `{placeholders}`. Unknown ones stay, so a typo is visible;
    /// what is filled in is never expanded again.
    pub fn render(&self, key: &str, values: &[(&str, &str)]) -> String {
        let mut rest = self.text(key);
        let mut out = String::new();
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            rest = &rest[open..];
            let found = values.iter().find(|(name, _)| {
                rest[1..].strip_prefix(*name).is_some_and(|after| after.starts_with('}'))
            });
            match found {
                Some((name, value)) => {
                    out.push_str(value);
                    rest = &rest[name.len() + 2..];
                }
                None => {
                    out.push('{');
                    rest = &rest[1..];
                }
            }
        }
        out + rest
    }

    fn own(&self, server: Uuid, target: &Target) -> Option<Rule> {
        let o = self.servers.get(&server)?;
        match target {
            Target::Cpu => o.cpu,
            Target::Memory => o.memory,
            Target::Disk => o.disk,
            Target::Offline => o.offline,
            Target::Swap => o.swap,
            Target::Load => o.load,
            Target::NetworkDown => o.network_down,
            Target::NetworkUp => o.network_up,
            Target::Temperature => o.temperature,
            Target::DiskFull | Target::MountFull(_) => o.disk_full,
            Target::Mount(m) => o.mounts.get(m).copied(),
            Target::Process(p) => o.processes.get(p).copied(),
        }
    }

    pub fn is_own(&self, server: Uuid, target: &Target) -> bool {
        self.own(server, target).is_some()
    }

    /// The rule in force: the disk's own, else the server's, else the default.
    pub fn rule(&self, server: Option<Uuid>, target: &Target) -> Rule {
        if let Some(rule) = server.and_then(|id| self.own(id, target)) {
            return rule;
        }
        match target {
            Target::Cpu => self.defaults.cpu,
            Target::Memory => self.defaults.memory,
            Target::Disk => self.defaults.disk,
            Target::Offline => self.defaults.offline,
            Target::Swap => self.defaults.swap,
            Target::Load => self.defaults.load,
            Target::NetworkDown => self.defaults.network_down,
            Target::NetworkUp => self.defaults.network_up,
            Target::Temperature => self.defaults.temperature,
            Target::DiskFull | Target::MountFull(_) => self.defaults.disk_full,
            Target::Mount(_) => self.rule(server, &Target::Disk),
            Target::Process(_) => Rule::new(0.0, 60),
        }
    }

    /// Sets a default (`server` is `None`) or a server's own rule.
    pub fn set(&mut self, server: Option<Uuid>, target: &Target, rule: Rule) {
        let Some(id) = server else {
            match target {
                Target::Cpu => self.defaults.cpu = rule,
                Target::Memory => self.defaults.memory = rule,
                Target::Disk => self.defaults.disk = rule,
                Target::Offline => self.defaults.offline = rule,
                Target::Swap => self.defaults.swap = rule,
                Target::Load => self.defaults.load = rule,
                Target::NetworkDown => self.defaults.network_down = rule,
                Target::NetworkUp => self.defaults.network_up = rule,
                Target::Temperature => self.defaults.temperature = rule,
                Target::DiskFull => self.defaults.disk_full = rule,
                Target::MountFull(_) | Target::Mount(_) | Target::Process(_) => {}
            }
            return;
        };
        let o = self.servers.entry(id).or_default();
        match target {
            Target::Cpu => o.cpu = Some(rule),
            Target::Memory => o.memory = Some(rule),
            Target::Disk => o.disk = Some(rule),
            Target::Offline => o.offline = Some(rule),
            Target::Swap => o.swap = Some(rule),
            Target::Load => o.load = Some(rule),
            Target::NetworkDown => o.network_down = Some(rule),
            Target::NetworkUp => o.network_up = Some(rule),
            Target::Temperature => o.temperature = Some(rule),
            Target::DiskFull => o.disk_full = Some(rule),
            Target::MountFull(_) => {}
            Target::Mount(m) => {
                o.mounts.insert(m.clone(), rule);
            }
            Target::Process(p) => {
                o.processes.insert(p.clone(), rule);
            }
        }
    }

    /// Drops a server's own rule, so it follows the level above again.
    pub fn inherit(&mut self, server: Uuid, target: &Target) {
        let Some(o) = self.servers.get_mut(&server) else { return };
        match target {
            Target::Cpu => o.cpu = None,
            Target::Memory => o.memory = None,
            Target::Disk => o.disk = None,
            Target::Offline => o.offline = None,
            Target::Swap => o.swap = None,
            Target::Load => o.load = None,
            Target::NetworkDown => o.network_down = None,
            Target::NetworkUp => o.network_up = None,
            Target::DiskFull => o.disk_full = None,
            Target::MountFull(_) => {}
            Target::Temperature => o.temperature = None,
            Target::Mount(m) => {
                o.mounts.remove(m);
            }
            Target::Process(p) => {
                o.processes.remove(p);
            }
        }
        self.prune(server);
    }

    /// Forgets a server that no longer differs from the default.
    fn prune(&mut self, server: Uuid) {
        if self.servers.get(&server) == Some(&Overrides::default()) {
            self.servers.remove(&server);
        }
    }

    pub fn recipients(&self, server: Option<Uuid>) -> &[String] {
        server
            .and_then(|id| self.servers.get(&id))
            .map(|o| &o.recipients)
            .filter(|r| !r.is_empty())
            .unwrap_or(&self.mail.recipients)
    }

    /// Sets the default recipients (`server` is `None`) or a server's own.
    pub fn set_recipients(&mut self, server: Option<Uuid>, recipients: Vec<String>) {
        match server {
            None => self.mail.recipients = recipients,
            Some(id) => {
                self.servers.entry(id).or_default().recipients = recipients;
                self.prune(id);
            }
        }
    }

    pub fn is_valid(&self) -> bool {
        let after = |r: &Rule| (0..=86_400).contains(&r.after_secs);
        let limits = |target: Target, r: &Rule| {
            after(r)
                && (1.0..=target.max()).contains(&r.limit)
                && r.warn.map_or(true, |w| w >= 1.0 && w < r.limit)
        };
        let offline = |r: &Rule| (OFFLINE_THRESHOLD_SECS..=86_400).contains(&r.after_secs);
        let addresses = |list: &[String]| {
            list.len() <= MAX_RECIPIENTS && list.iter().all(|a| is_address(a))
        };
        let d = &self.defaults;
        let texts = self.texts.iter().all(|(key, text)| {
            TEXTS.iter().any(|t| t.0 == key)
                && text.len() <= MAX_TEXT_LEN
                && !text.chars().any(char::is_control)
        });
        texts
            && self.maintenance.len() <= MAX_WINDOWS
            && self.maintenance.iter().all(Window::is_valid)
            && limits(Target::Cpu, &d.cpu)
            && limits(Target::Memory, &d.memory)
            && limits(Target::Disk, &d.disk)
            && limits(Target::Swap, &d.swap)
            && limits(Target::Load, &d.load)
            && limits(Target::NetworkDown, &d.network_down)
            && limits(Target::NetworkUp, &d.network_up)
            && limits(Target::Temperature, &d.temperature)
            && limits(Target::DiskFull, &d.disk_full)
            && d.disk_full.warn.is_none()
            && self.servers.values().all(|o| o.disk_full.map_or(true, |r| limits(Target::DiskFull, &r) && r.warn.is_none()))
            && offline(&d.offline)
            && addresses(&self.mail.recipients)
            && (self.mail.remind_after_secs == 0
                || (300..=7 * 86_400).contains(&self.mail.remind_after_secs))
            && self.servers.len() <= MAX_SERVERS
            && self.servers.values().all(|o| {
                [
                    (Target::Cpu, o.cpu),
                    (Target::Memory, o.memory),
                    (Target::Disk, o.disk),
                    (Target::Swap, o.swap),
                    (Target::Load, o.load),
                    (Target::Temperature, o.temperature),
                    (Target::NetworkDown, o.network_down),
                    (Target::NetworkUp, o.network_up),
                ]
                .into_iter()
                .all(|(t, r)| r.map_or(true, |r| limits(t, &r)))
                    && o.offline.iter().all(offline)
                    && o.mounts.len() <= MAX_MOUNTS
                    && o.mounts.iter().all(|(m, r)| m.len() <= 256 && limits(Target::Disk, r))
                    && o.processes.len() <= MAX_PROCESSES
                    && o.processes.iter().all(|(p, r)| is_process_name(p) && after(r))
                    && addresses(&o.recipients)
            })
    }
}

fn is_address(a: &str) -> bool {
    let clean = a.len() <= 254 && !a.chars().any(|c| c.is_control() || c.is_whitespace() || c == ',');
    clean && a.split_once('@').is_some_and(|(user, host)| !user.is_empty() && !host.is_empty())
}

pub fn is_process_name(p: &str) -> bool {
    !p.trim().is_empty() && p.len() <= 64 && !p.chars().any(char::is_control)
}

/// Response of `GET /api/alerts`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertConfig {
    pub settings: AlertSettings,
    /// False when the server has no mailer configured.
    pub mail_configured: bool,
    pub webhook_configured: bool,
    /// The zone maintenance windows are written in.
    #[serde(default)]
    pub timezone: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maintenance_windows_repeat_weekly_and_cross_midnight() {
        let id = Uuid::from_u128(1);
        let mut s = AlertSettings::default();
        // Sunday 23:00, two hours.
        s.maintenance.push(Window { server: Some(id), days: vec![7], start: 23 * 60, minutes: 120 });
        assert!(s.is_valid());
        assert!(s.in_maintenance(Some(id), 7, 23 * 60));
        assert!(s.in_maintenance(Some(id), 1, 59));
        assert!(!s.in_maintenance(Some(id), 1, 60));
        assert!(!s.in_maintenance(Some(id), 7, 59));
        assert!(!s.in_maintenance(None, 7, 23 * 60));
        s.maintenance[0].server = None;
        assert!(s.in_maintenance(None, 7, 23 * 60));
        s.maintenance[0].days = vec![0];
        assert!(!s.is_valid());
    }

    #[test]
    fn texts_can_be_changed_and_put_back() {
        let mut s = AlertSettings::default();
        let values = [("level", "ALARM"), ("server", "{level}")];
        assert_eq!(s.render("offline", &values), "ALARM {level}: offline");
        s.set_text("offline", "{server} is gone {oops} {");
        assert_eq!(s.render("offline", &values), "{level} is gone {oops} {");
        assert!(s.is_valid());
        s.set_text("offline", "  ");
        assert!(s.texts.is_empty());
        s.set_text("nonsense", "x");
        assert!(!s.is_valid());
    }

    const ID: Uuid = Uuid::from_u128(1);

    #[test]
    fn the_most_specific_rule_wins() {
        let mut s = AlertSettings::default();
        let mnt = Target::Mount("/mnt".into());
        assert_eq!(s.rule(Some(ID), &mnt).limit, 90.0);
        s.set(Some(ID), &Target::Disk, Rule::new(80.0, 0));
        assert_eq!(s.rule(Some(ID), &mnt).limit, 80.0);
        s.set(Some(ID), &mnt, Rule::new(95.0, 0));
        assert_eq!(s.rule(Some(ID), &mnt).limit, 95.0);
        assert_eq!(s.rule(None, &Target::Disk).limit, 90.0);
        s.inherit(ID, &mnt);
        s.inherit(ID, &Target::Disk);
        assert!(s.servers.is_empty());
    }

    #[test]
    fn values_outside_their_range_are_invalid() {
        let ok = AlertSettings::default();
        assert!(ok.is_valid());
        for (server, target, rule) in [
            (None, Target::Cpu, Rule::new(0.0, 0)),
            (None, Target::Memory, Rule::new(101.0, 0)),
            (Some(ID), Target::Disk, Rule::new(f64::NAN, 0)),
            (Some(ID), Target::Mount("/".into()), Rule::new(50.0, -1)),
            (Some(ID), Target::Offline, Rule::new(0.0, 10)),
        ] {
            let mut s = ok.clone();
            s.set(server, &target, rule);
            assert!(!s.is_valid(), "{target:?}");
        }
    }

    #[test]
    fn warning_recipients_and_processes_are_checked() {
        let mut s = AlertSettings::default();
        s.defaults.cpu.warn = Some(95.0);
        assert!(!s.is_valid(), "warning must be below critical");
        s.defaults.cpu.warn = Some(80.0);
        s.set_recipients(Some(ID), vec!["a@b.se".into()]);
        s.set(Some(ID), &Target::Process("nginx".into()), Rule::new(0.0, 60));
        assert!(s.is_valid());
        assert_eq!(s.recipients(Some(ID)), ["a@b.se"]);
        assert!(s.recipients(None).is_empty());
        s.set_recipients(None, vec!["not an address".into()]);
        assert!(!s.is_valid());
        s.set_recipients(None, vec![]);
        s.set_recipients(Some(ID), vec![]);
        s.inherit(ID, &Target::Process("nginx".into()));
        assert!(s.servers.is_empty());
    }

    #[test]
    fn older_saved_settings_still_load() {
        let old = r#"{"defaults":{"cpu":{"enabled":true,"limit":75.0,"after_secs":60}}}"#;
        let s: AlertSettings = serde_json::from_str(old).unwrap();
        assert_eq!((s.defaults.cpu.limit, s.defaults.swap.enabled), (75.0, false));
        assert!(s.mail.send_ok && s.mail.enabled && s.webhook.enabled);
    }

    #[test]
    fn survives_a_round_trip_as_json() {
        let mut s = AlertSettings::default();
        s.set(Some(ID), &Target::Mount("/mnt".into()), Rule::new(95.0, 60));
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<AlertSettings>(&json).unwrap(), s);
    }
}
