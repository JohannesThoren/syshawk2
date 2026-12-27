//! The popup for editing alarm settings.

use ratatui::{
    crossterm::event::KeyCode,
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, Clear, Paragraph},
    Frame,
};
use shawk_common::{AlertConfig, ProbeSummary, Rule, Target};
use uuid::Uuid;

/// A server that can be given its own rules.
pub struct Server {
    pub id: Uuid,
    pub name: String,
    pub mounts: Vec<String>,
}

impl From<&ProbeSummary> for Server {
    fn from(p: &ProbeSummary) -> Self {
        let disks = p.latest.iter().flat_map(|s| &s.disks);
        Self {
            id: p.id,
            name: p.name.clone(),
            mounts: disks.filter(|d| !d.is_removable).map(|d| d.mount_point.clone()).collect(),
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Editing,
    Save,
    Cancel,
}

pub struct Editor {
    pub config: AlertConfig,
    servers: Vec<Server>,
    /// 0 is the default for all servers, n is `servers[n - 1]`.
    scope: usize,
    row: usize,
    pub error: Option<String>,
}

impl Editor {
    pub fn new(config: AlertConfig, servers: Vec<Server>) -> Self {
        Self { config, servers, scope: 0, row: 0, error: None }
    }

    fn server(&self) -> Option<&Server> {
        self.scope.checked_sub(1).map(|i| &self.servers[i])
    }

    fn rows(&self) -> Vec<(Target, String)> {
        let mut rows = vec![
            (Target::Cpu, "cpu".to_string()),
            (Target::Memory, "memory".to_string()),
            (Target::Disk, "disks".to_string()),
            (Target::Offline, "offline".to_string()),
        ];
        let mounts = self.server().into_iter().flat_map(|s| &s.mounts);
        rows.extend(mounts.map(|m| (Target::Mount(m.clone()), m.clone())));
        rows
    }

    pub fn key(&mut self, key: KeyCode) -> Outcome {
        let scopes = self.servers.len() + 1;
        match key {
            KeyCode::Up | KeyCode::Char('k') => self.row = self.row.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.row = (self.row + 1).min(self.rows().len() - 1),
            KeyCode::Tab => (self.scope, self.row) = ((self.scope + 1) % scopes, 0),
            KeyCode::BackTab => (self.scope, self.row) = ((self.scope + scopes - 1) % scopes, 0),
            KeyCode::Left => self.change(|r, _| r.limit = (r.limit - 1.0).clamp(1.0, 100.0)),
            KeyCode::Right => self.change(|r, _| r.limit = (r.limit + 1.0).clamp(1.0, 100.0)),
            KeyCode::Char('-') => self.change(|r, min| r.after_secs = (r.after_secs - 30).clamp(min, 86_400)),
            KeyCode::Char('+') => self.change(|r, min| r.after_secs = (r.after_secs + 30).clamp(min, 86_400)),
            KeyCode::Char(' ') => self.change(|r, _| r.enabled = !r.enabled),
            KeyCode::Char('r') => {
                if let Some(id) = self.server().map(|s| s.id) {
                    let target = self.rows()[self.row].0.clone();
                    self.config.settings.inherit(id, &target);
                }
            }
            KeyCode::Enter => return Outcome::Save,
            KeyCode::Esc | KeyCode::Char('q') => return Outcome::Cancel,
            _ => {}
        }
        Outcome::Editing
    }

    /// Changes the selected rule. The second argument is the shortest time allowed.
    fn change(&mut self, edit: impl FnOnce(&mut Rule, i64)) {
        let id = self.server().map(|s| s.id);
        let target = self.rows()[self.row].0.clone();
        let before = self.config.settings.rule(id, &target);
        let mut rule = before;
        edit(&mut rule, if target == Target::Offline { 30 } else { 0 });
        // Only a real change gives a server a rule of its own.
        if rule != before {
            self.config.settings.set(id, &target, rule);
        }
    }

    pub fn draw(&self, f: &mut Frame) {
        let id = self.server().map(|s| s.id);
        let scope = self.server().map_or("all servers (default)", |s| s.name.as_str());
        let dim = Style::new().add_modifier(Modifier::DIM);
        let mut lines = vec![Line::from(format!(" ‹ {scope} ›")), Line::default()];
        for (i, (target, label)) in self.rows().into_iter().enumerate() {
            let rule = self.config.settings.rule(id, &target);
            let own = id.map_or(true, |id| self.config.settings.is_own(id, &target));
            let limit = if target == Target::Offline { String::new() } else { format!("{:.0} %", rule.limit) };
            let label: String = label.chars().take(16).collect();
            let line = Line::from(format!(
                " [{}] {label:<16} {limit:>6} {:>7} s {}",
                if rule.enabled { "x" } else { " " },
                rule.after_secs,
                if id.is_some() && own { "*" } else { " " },
            ));
            let mut style = if own { Style::new() } else { dim };
            if i == self.row {
                style = style.add_modifier(Modifier::REVERSED);
            }
            lines.push(line.style(style));
        }
        lines.push(Line::default());
        if !self.config.mail_enabled {
            lines.push(Line::from(" mail is off on the server"));
        }
        if let Some(e) = &self.error {
            lines.push(Line::from(format!(" {e}")));
        }
        for help in [
            " tab server · ↑/↓ row · space on/off",
            " ←/→ limit · -/+ time · r use default",
            " enter save · esc cancel",
        ] {
            lines.push(Line::from(help).style(dim));
        }

        let area = f.area();
        let (width, height) = (48.min(area.width), (lines.len() as u16 + 2).min(area.height));
        let popup = Rect::new((area.width - width) / 2, (area.height - height) / 2, width, height)
            .intersection(area);
        // Keep the selected row visible in a short terminal.
        let scroll = (self.row as u16 + 3).saturating_sub(height.saturating_sub(2));
        f.render_widget(Clear, popup);
        f.render_widget(
            Paragraph::new(lines).scroll((scroll, 0)).block(Block::bordered().title("alarms")),
            popup,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};
    use shawk_common::AlertSettings;

    const ID: Uuid = Uuid::from_u128(1);

    fn editor() -> Editor {
        let config = AlertConfig { settings: AlertSettings::default(), mail_enabled: true };
        Editor::new(config, vec![Server { id: ID, name: "tellus".into(), mounts: vec!["/mnt".into()] }])
    }

    #[test]
    fn edits_the_default_within_bounds() {
        let mut e = editor();
        e.key(KeyCode::Left);
        for _ in 0..3 {
            e.key(KeyCode::Down);
        }
        for _ in 0..20 {
            e.key(KeyCode::Char('-'));
        }
        let s = &e.config.settings;
        assert_eq!((s.defaults.cpu.limit, s.defaults.offline.after_secs), (89.0, 30));
        assert!(s.servers.is_empty() && s.is_valid());
        assert_eq!(e.key(KeyCode::Enter), Outcome::Save);
        assert_eq!(e.key(KeyCode::Esc), Outcome::Cancel);
    }

    #[test]
    fn gives_one_server_and_disk_its_own_rule_and_can_undo_it() {
        let mut e = editor();
        e.key(KeyCode::Tab);
        for _ in 0..9 {
            e.key(KeyCode::Down);
        }
        e.key(KeyCode::Char(' '));
        let mnt = Target::Mount("/mnt".into());
        assert!(!e.config.settings.rule(Some(ID), &mnt).enabled);
        assert!(e.config.settings.rule(None, &Target::Disk).enabled);
        e.key(KeyCode::Char('r'));
        assert!(e.config.settings.servers.is_empty());
    }

    #[test]
    fn popup_fits_any_terminal() {
        for (w, h) in [(100, 32), (20, 4)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| editor().draw(f)).unwrap();
        }
    }
}
