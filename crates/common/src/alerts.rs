//! When to raise an alarm. Editable from the web and terminal dashboards.

use crate::OFFLINE_THRESHOLD_SECS;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

const MAX_SERVERS: usize = 1000;
const MAX_MOUNTS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub enabled: bool,
    /// Percent. Unused for the offline rule.
    pub limit: f64,
    /// How long before mailing; for the offline rule, how long a silence.
    pub after_secs: i64,
}

impl Rule {
    pub const fn new(limit: f64, after_secs: i64) -> Self {
        Self { enabled: true, limit, after_secs }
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
    /// One disk on one server, by mount point.
    Mount(String),
}

/// The rules used by every server that has none of its own.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    pub cpu: Rule,
    pub memory: Rule,
    pub disk: Rule,
    pub offline: Rule,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            cpu: Rule::new(90.0, 300),
            memory: Rule::new(90.0, 300),
            disk: Rule::new(90.0, 300),
            offline: Rule::new(0.0, 120),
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mounts: BTreeMap<String, Rule>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AlertSettings {
    pub defaults: Limits,
    #[serde(default)]
    pub servers: BTreeMap<Uuid, Overrides>,
}

impl AlertSettings {
    fn own(&self, server: Uuid, target: &Target) -> Option<Rule> {
        let o = self.servers.get(&server)?;
        match target {
            Target::Cpu => o.cpu,
            Target::Memory => o.memory,
            Target::Disk => o.disk,
            Target::Offline => o.offline,
            Target::Mount(m) => o.mounts.get(m).copied(),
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
            Target::Mount(_) => self.rule(server, &Target::Disk),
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
                Target::Mount(_) => {}
            }
            return;
        };
        let o = self.servers.entry(id).or_default();
        match target {
            Target::Cpu => o.cpu = Some(rule),
            Target::Memory => o.memory = Some(rule),
            Target::Disk => o.disk = Some(rule),
            Target::Offline => o.offline = Some(rule),
            Target::Mount(m) => {
                o.mounts.insert(m.clone(), rule);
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
            Target::Mount(m) => {
                o.mounts.remove(m);
            }
        }
        if *o == Overrides::default() {
            self.servers.remove(&server);
        }
    }

    pub fn is_valid(&self) -> bool {
        let percent = |r: &Rule| (1.0..=100.0).contains(&r.limit) && (0..=86_400).contains(&r.after_secs);
        let offline = |r: &Rule| (OFFLINE_THRESHOLD_SECS..=86_400).contains(&r.after_secs);
        let d = &self.defaults;
        percent(&d.cpu)
            && percent(&d.memory)
            && percent(&d.disk)
            && offline(&d.offline)
            && self.servers.len() <= MAX_SERVERS
            && self.servers.values().all(|o| {
                [o.cpu, o.memory, o.disk].iter().flatten().all(percent)
                    && o.offline.iter().all(offline)
                    && o.mounts.len() <= MAX_MOUNTS
                    && o.mounts.iter().all(|(m, r)| m.len() <= 256 && percent(r))
            })
    }
}

/// Response of `GET /api/alerts`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertConfig {
    pub settings: AlertSettings,
    /// False when the server has no mailer configured.
    pub mail_enabled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn survives_a_round_trip_as_json() {
        let mut s = AlertSettings::default();
        s.set(Some(ID), &Target::Mount("/mnt".into()), Rule::new(95.0, 60));
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<AlertSettings>(&json).unwrap(), s);
    }
}
