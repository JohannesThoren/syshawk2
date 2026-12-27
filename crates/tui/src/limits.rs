//! The popup for editing alarm settings.

use ratatui::{
    crossterm::event::KeyCode,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, Clear, Paragraph, Wrap},
    Frame,
};
use shawk_common::{alerts::{is_process_name, Window, TEXTS}, AlertConfig, ProbeSummary, Rule, Target};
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
    /// Send a test message.
    Test,
    Cancel,
}

/// One line of the popup.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    Rule(Target, String),
    Recipients,
    SendOk,
    Remind,
    MailOn,
    WebhookOn,
    /// One message text, by index in `TEXTS`.
    Text(usize),
    /// A maintenance window, by index in the settings.
    Window(usize),
}

/// What is being typed.
#[derive(Debug, Clone, Copy)]
enum Field {
    Process,
    Recipients,
    Text(usize),
    Window,
}

pub struct Editor {
    pub config: AlertConfig,
    servers: Vec<Server>,
    /// 0 is the default for all servers, n is `servers[n - 1]`.
    scope: usize,
    row: usize,
    typing: Option<(Field, String)>,
    pub error: Option<String>,
}

impl Editor {
    pub fn new(config: AlertConfig, servers: Vec<Server>) -> Self {
        Self { config, servers, scope: 0, row: 0, typing: None, error: None }
    }

    fn server(&self) -> Option<&Server> {
        self.scope.checked_sub(1).map(|i| &self.servers[i])
    }

    fn id(&self) -> Option<Uuid> {
        self.server().map(|s| s.id)
    }

    fn rows(&self) -> Vec<Row> {
        let rule = |t: Target, label: &str| Row::Rule(t, label.to_string());
        let mut rows = vec![
            rule(Target::Cpu, "cpu"),
            rule(Target::Memory, "memory"),
            rule(Target::Swap, "swap"),
            rule(Target::Load, "load"),
            rule(Target::NetworkDown, "download"),
            rule(Target::NetworkUp, "upload"),
            rule(Target::Temperature, "temp °C"),
            rule(Target::Disk, "disks"),
            rule(Target::DiskFull, "full within"),
            rule(Target::Offline, "offline"),
        ];
        if let Some(s) = self.server() {
            rows.extend(s.mounts.iter().map(|m| rule(Target::Mount(m.clone()), m)));
            let own = self.config.settings.servers.get(&s.id);
            let watched = own.into_iter().flat_map(|o| o.processes.keys());
            rows.extend(watched.map(|p| rule(Target::Process(p.clone()), &if p.contains(':') { p.clone() } else { format!("proc {p}") })));
        }
        rows.push(Row::Recipients);
        if self.server().is_none() {
            rows.extend([Row::SendOk, Row::Remind, Row::MailOn, Row::WebhookOn]);
            rows.extend((0..TEXTS.len()).map(Row::Text));
        }
        let id = self.id();
        let windows = self.config.settings.maintenance.iter().enumerate();
        rows.extend(windows.filter(|(_, w)| w.server == id).map(|(i, _)| Row::Window(i)));
        rows
    }

    fn selected(&self) -> Row {
        self.rows()[self.row].clone()
    }

    pub fn key(&mut self, key: KeyCode) -> Outcome {
        if self.typing.is_some() {
            self.type_key(key);
            return Outcome::Editing;
        }
        let scopes = self.servers.len() + 1;
        let last = self.rows().len() - 1;
        match key {
            KeyCode::Up | KeyCode::Char('k') => self.row = self.row.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.row = (self.row + 1).min(last),
            KeyCode::Tab => (self.scope, self.row) = ((self.scope + 1) % scopes, 0),
            KeyCode::BackTab => (self.scope, self.row) = ((self.scope + scopes - 1) % scopes, 0),
            KeyCode::Left => self.step(-1.0),
            KeyCode::Right => self.step(1.0),
            KeyCode::Char('[') => self.warn(-1.0),
            KeyCode::Char(']') => self.warn(1.0),
            KeyCode::Char('-') => self.time(-1),
            KeyCode::Char('+') => self.time(1),
            KeyCode::Char(' ') => match self.selected() {
                Row::SendOk => self.config.settings.mail.send_ok ^= true,
                Row::MailOn => self.config.settings.mail.enabled ^= true,
                Row::WebhookOn => self.config.settings.webhook.enabled ^= true,
                _ => self.change(|r, _| r.enabled = !r.enabled),
            },
            KeyCode::Char('a') if self.server().is_some() => {
                self.typing = Some((Field::Process, String::new()))
            }
            KeyCode::Char('s') => return Outcome::Test,
            KeyCode::Char('w') => self.typing = Some((Field::Window, String::new())),
            KeyCode::Char('r') if matches!(self.selected(), Row::Window(_)) => {
                if let Row::Window(i) = self.selected() {
                    self.config.settings.maintenance.remove(i);
                    self.row = self.row.min(self.rows().len() - 1);
                }
            }
            KeyCode::Char('e') if matches!(self.selected(), Row::Text(_)) => {
                if let Row::Text(i) = self.selected() {
                    let text = self.config.settings.text(TEXTS[i].0).to_string();
                    self.typing = Some((Field::Text(i), text));
                }
            }
            KeyCode::Char('r') if matches!(self.selected(), Row::Text(_)) => {
                if let Row::Text(i) = self.selected() {
                    self.config.settings.set_text(TEXTS[i].0, "");
                }
            }
            KeyCode::Char('e') => {
                let id = self.id();
                let own = match id {
                    Some(id) => self.config.settings.servers.get(&id).map(|o| o.recipients.clone()),
                    None => Some(self.config.settings.mail.recipients.clone()),
                };
                self.typing = Some((Field::Recipients, own.unwrap_or_default().join(", ")));
            }
            KeyCode::Char('r') => {
                if let (Some(id), Row::Rule(target, _)) = (self.id(), self.selected()) {
                    self.config.settings.inherit(id, &target);
                    self.row = self.row.min(self.rows().len() - 1);
                }
            }
            KeyCode::Enter => return Outcome::Save,
            KeyCode::Esc | KeyCode::Char('q') => return Outcome::Cancel,
            _ => {}
        }
        Outcome::Editing
    }

    fn type_key(&mut self, key: KeyCode) {
        let Some((field, text)) = &mut self.typing else { return };
        match key {
            KeyCode::Char(c) if text.len() + c.len_utf8() <= if matches!(field, Field::Text(_)) { 200 } else { 512 } => {
                text.push(c)
            }
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Esc => self.typing = None,
            KeyCode::Enter => {
                let (field, text) = (*field, text.trim().to_string());
                self.typing = None;
                let id = self.id();
                match field {
                    Field::Recipients => {
                        let list = text.split(',').map(str::trim).filter(|a| !a.is_empty());
                        let list = list.map(str::to_string).collect();
                        self.config.settings.set_recipients(id, list);
                    }
                    Field::Process if is_process_name(&text) => {
                        let target = Target::Process(text);
                        let rule = self.config.settings.rule(id, &target);
                        self.config.settings.set(id, &target, rule);
                    }
                    Field::Process => {}
                    Field::Window => match parse_window(&text, self.id()) {
                        Some(w) => {
                            self.config.settings.maintenance.push(w);
                            self.error = None;
                            // Show what was added.
                            self.row = self.rows().len() - 1;
                        }
                        None => self.error = Some("write e.g. sun 03:00 60, or mon-fri 22:00 120".into()),
                    },
                    Field::Text(i) => self.config.settings.set_text(TEXTS[i].0, &text),
                }
            }
            _ => {}
        }
    }

    /// ← and → move the critical limit, or the reminder in quarters of an hour.
    fn step(&mut self, by: f64) {
        match self.selected() {
            Row::Remind => {
                let mail = &mut self.config.settings.mail;
                let next = mail.remind_after_secs + by as i64 * 900;
                mail.remind_after_secs = next.clamp(0, 7 * 86_400);
            }
            Row::Rule(target, _) if target.has_limit() => {
                let max = target.max();
                self.change(|r, _| r.limit = (r.limit + by).clamp(1.0, max));
            }
            _ => {}
        }
    }

    /// `]` on a rule without a warning adds one; going below 1 removes it.
    fn warn(&mut self, by: f64) {
        // A forecast has only the one level.
        if matches!(self.selected(), Row::Rule(Target::DiskFull | Target::MountFull(_), _)) {
            return;
        }
        let Row::Rule(target, _) = self.selected() else { return };
        if !target.has_limit() {
            return;
        }
        self.change(|r, _| {
            r.warn = match r.warn {
                Some(w) => Some(w + by).filter(|w| *w >= 1.0).map(|w| w.min(r.limit - 1.0)),
                None if by > 0.0 => Some((r.limit - 10.0).max(1.0)).filter(|w| *w < r.limit),
                None => None,
            }
        });
    }

    fn time(&mut self, sign: i64) {
        if self.selected() == Row::Remind {
            return self.step(sign as f64);
        }
        self.change(|r, min| r.after_secs = (r.after_secs + sign * 30).clamp(min, 86_400));
    }

    /// Changes the selected rule. The second argument is the shortest time allowed.
    fn change(&mut self, edit: impl FnOnce(&mut Rule, i64)) {
        let Row::Rule(target, _) = self.selected() else { return };
        let id = self.id();
        let before = self.config.settings.rule(id, &target);
        let mut rule = before;
        edit(&mut rule, if target == Target::Offline { 30 } else { 0 });
        // Only a real change gives a server a rule of its own.
        if rule != before {
            self.config.settings.set(id, &target, rule);
        }
    }

    pub fn draw(&self, f: &mut Frame) {
        let id = self.id();
        let settings = &self.config.settings;
        let scope = self.server().map_or("all servers (default)", |s| s.name.as_str());
        let dim = Style::new().add_modifier(Modifier::DIM);
        let mut lines = vec![
            Line::from(format!(" ‹ {scope} ›")),
            Line::from("                      warn   crit    time").style(dim),
        ];
        for (i, row) in self.rows().into_iter().enumerate() {
            let tick = |on: bool| if on { "x" } else { " " };
            let (text, own) = match &row {
                Row::Rule(target, label) => {
                    let rule = settings.rule(id, target);
                    let own = id.map_or(true, |id| settings.is_own(id, target));
                    let value = |v: Option<f64>| match v {
                        Some(v) if target.has_limit() => format!("{v:.0}"),
                        _ if target.has_limit() => "-".to_string(),
                        _ => String::new(),
                    };
                    let label: String = label.chars().take(14).collect();
                    let text = format!(
                        " [{}] {label:<14} {:>6} {:>6} {:>5} s {:<4}{}",
                        tick(rule.enabled),
                        value(rule.warn),
                        value(Some(rule.limit)),
                        rule.after_secs,
                        target.unit(),
                        if id.is_some() && own { "*" } else { "" },
                    );
                    (text, own)
                }
                Row::Recipients => {
                    let own = id.and_then(|id| settings.servers.get(&id));
                    let own = own.is_some_and(|o| !o.recipients.is_empty());
                    let list = settings.recipients(id).join(", ");
                    let list = if list.is_empty() { "ALERT_TO".to_string() } else { list };
                    (format!(" to: {list}"), id.is_none() || own)
                }
                Row::SendOk => (format!(" [{}] mail on recovery", tick(settings.mail.send_ok)), true),
                Row::Remind => {
                    let mins = settings.mail.remind_after_secs / 60;
                    let every = if mins == 0 { "never".to_string() } else { format!("every {mins} min") };
                    (format!("     remind {every}"), true)
                }
                Row::Text(i) => {
                    let (key, label, _) = TEXTS[*i];
                    let changed = settings.texts.contains_key(key);
                    let mark = if changed { "*" } else { " " };
                    (format!("{mark}{label}: {}", settings.text(key)), changed)
                }
                Row::Window(i) => {
                    let w = &settings.maintenance[*i];
                    let zone = &self.config.timezone;
                    (format!(" quiet {} {zone}", window_text(w)), true)
                }
                Row::MailOn | Row::WebhookOn => {
                    let (on, name, set_up) = if row == Row::MailOn {
                        (settings.mail.enabled, "send mail", self.config.mail_configured)
                    } else {
                        (settings.webhook.enabled, "send webhook", self.config.webhook_configured)
                    };
                    let note = if set_up { "" } else { " (not set up)" };
                    (format!(" [{}] {name}{note}", tick(on)), true)
                }
            };
            let mut style = if own { Style::new() } else { dim };
            if i == self.row {
                style = style.add_modifier(Modifier::REVERSED);
            }
            lines.push(Line::from(text).style(style));
        }
        // Below the rows and always in view: messages, typing and help.
        let mut footer = vec![Line::default()];
        if let Some(e) = &self.error {
            footer.push(Line::from(format!(" {e}")));
        }
        let typed = self.typing.as_ref().map(|(field, text)| {
            let what = match field {
                Field::Process => "watch name, service:x or docker:x",
                Field::Recipients => "recipients",
                Field::Window => "days, start, minutes",
                Field::Text(i) => TEXTS[*i].1,
            };
            // Long texts show their end, where the typing happens.
            let skip = text.chars().count().saturating_sub(46);
            let tail: String = text.chars().skip(skip).collect();
            if matches!(field, Field::Text(_)) {
                format!(" {tail}_")
            } else {
                format!(" {what}: {text}_")
            }
        });
        let typing = typed.is_some();
        let help: &[&str] = if typing {
            &[" enter ok · esc cancel"]
        } else {
            &[
                " tab server · ↑/↓ row · space on/off",
                " ←/→ critical · [ ] warning · -/+ time",
                " a watch · w window · e edit · r reset · s test",
                " enter save · esc cancel",
            ]
        };
        footer.extend(typed.map(Line::from));
        footer.extend(help.iter().map(|h| Line::from(*h).style(dim)));

        let area = f.area();
        let width = 52.min(area.width);
        // Word wrapping can need a row more than this; long messages get it.
        let inner = usize::from(width.saturating_sub(2)).max(1);
        let footer_height: usize = footer
            .iter()
            .map(|l| l.width().div_ceil(inner).max(1) + usize::from(l.width() > inner))
            .sum();
        let footer_height = footer_height as u16;
        let footer = Paragraph::new(footer).wrap(Wrap { trim: false });
        let height = (lines.len() as u16 + footer_height + 2).min(area.height);
        let popup = Rect::new((area.width - width) / 2, (area.height - height) / 2, width, height)
            .intersection(area);
        let block = Block::bordered().title("alarms");
        let [top, bottom] = Layout::vertical([Constraint::Min(0), Constraint::Length(footer_height)])
            .areas(block.inner(popup));
        // Keep the selected row visible in a short terminal.
        let scroll = (self.row as u16 + 3).saturating_sub(top.height);
        f.render_widget(Clear, popup);
        f.render_widget(block, popup);
        f.render_widget(Paragraph::new(lines).scroll((scroll, 0)), top);
        f.render_widget(footer, bottom);
    }
}

const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

fn window_text(w: &Window) -> String {
    let days = match w.days.as_slice() {
        [1, 2, 3, 4, 5, 6, 7] => "daily".to_string(),
        days => days.iter().filter_map(|d| DAYS.get(usize::from(*d).checked_sub(1)?).copied()).collect::<Vec<_>>().join(","),
    };
    format!("{days} {:02}:{:02} {} min", w.start / 60, w.start % 60, w.minutes)
}

/// "sun 03:00 60", "mon-fri 22:00 120", "sat,sun 0:00 480" or "daily 04:00 15".
fn parse_window(text: &str, server: Option<Uuid>) -> Option<Window> {
    let [days, start, minutes] = text.split_whitespace().collect::<Vec<_>>()[..] else { return None };
    let day = |name: &str| DAYS.iter().position(|d| *d == name).map(|i| i as u8 + 1);
    let mut chosen = Vec::new();
    for part in days.to_lowercase().split(',') {
        match part.split_once('-') {
            _ if part == "daily" => chosen.extend(1..=7),
            Some((from, to)) => {
                let (from, to) = (day(from)?, day(to)?);
                // "fri-mon" goes over the weekend.
                let length = (to + 7 - from) % 7;
                chosen.extend((0..=length).map(|n| (from - 1 + n) % 7 + 1));
            }
            None => chosen.push(day(part)?),
        }
    }
    chosen.sort_unstable();
    chosen.dedup();
    let (hour, minute) = start.split_once(':')?;
    let (hour, minute): (u16, u16) = (hour.parse().ok()?, minute.parse().ok()?);
    let minutes: u16 = minutes.parse().ok()?;
    (hour < 24 && minute < 60 && (1..=1440).contains(&minutes)).then(|| Window {
        server,
        days: chosen,
        start: hour * 60 + minute,
        minutes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};
    use shawk_common::AlertSettings;

    const ID: Uuid = Uuid::from_u128(1);

    fn editor() -> Editor {
        let config = AlertConfig { settings: AlertSettings::default(), mail_configured: true, webhook_configured: false, timezone: "UTC".into() };
        Editor::new(config, vec![Server { id: ID, name: "tellus".into(), mounts: vec!["/mnt".into()] }])
    }

    #[test]
    fn edits_the_default_within_bounds() {
        let mut e = editor();
        e.key(KeyCode::Left);
        for _ in 0..9 {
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
        for _ in 0..10 {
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
    fn adds_a_warning_a_process_and_recipients() {
        let mut e = editor();
        e.key(KeyCode::Char(']'));
        assert_eq!(e.config.settings.defaults.cpu.warn, Some(80.0));
        e.key(KeyCode::Tab);
        for (open, text) in [('a', "nginx"), ('e', "a@b.se, c@d.se")] {
            e.key(KeyCode::Char(open));
            text.chars().for_each(|c| {
                e.key(KeyCode::Char(c));
            });
            assert_eq!(e.key(KeyCode::Enter), Outcome::Editing);
        }
        let s = &e.config.settings;
        assert!(s.is_own(ID, &Target::Process("nginx".into())));
        assert_eq!(s.recipients(Some(ID)), ["a@b.se", "c@d.se"]);
        assert!(s.is_valid());
    }

    #[test]
    fn switches_mail_and_webhook_off() {
        let mut e = editor();
        e.row = e.rows().iter().position(|r| *r == Row::WebhookOn).unwrap();
        e.key(KeyCode::Char(' '));
        e.key(KeyCode::Up);
        e.key(KeyCode::Char(' '));
        let s = &e.config.settings;
        assert!(!s.mail.enabled && !s.webhook.enabled);
    }

    #[test]
    fn adds_and_removes_a_maintenance_window() {
        let mut e = editor();
        e.key(KeyCode::Tab);
        e.key(KeyCode::Char('w'));
        for c in "fri-mon 3:05 90".chars() {
            e.key(KeyCode::Char(c));
        }
        e.key(KeyCode::Enter);
        let w = e.config.settings.maintenance[0].clone();
        assert_eq!((w.server, w.days.clone(), w.start, w.minutes), (Some(ID), vec![1, 5, 6, 7], 185, 90));
        assert_eq!(window_text(&w), "mon,fri,sat,sun 03:05 90 min");
        assert!(parse_window("xyz 03:00 60", None).is_none() && parse_window("sun 24:00 60", None).is_none());
        e.row = e.rows().len() - 1;
        e.key(KeyCode::Char('r'));
        assert!(e.config.settings.maintenance.is_empty());
    }

    #[test]
    fn messages_stay_visible_in_a_small_terminal() {
        let mut e = editor();
        e.error = Some("mail: sent · webhook: webhook answered 500".into());
        let mut terminal = Terminal::new(TestBackend::new(72, 22)).unwrap();
        terminal.draw(|f| e.draw(f)).unwrap();
        let screen: String = terminal.backend().buffer().content.iter().map(|c| c.symbol()).collect();
        assert!(screen.contains("answered 500") && screen.contains("enter save"));
    }

    #[test]
    fn edits_and_resets_a_message_text() {
        let mut e = editor();
        e.row = e.rows().iter().position(|r| *r == Row::Text(2)).unwrap();
        e.key(KeyCode::Char('e'));
        e.key(KeyCode::Char('!'));
        e.key(KeyCode::Enter);
        assert_eq!(e.config.settings.text("offline"), "{level} {server}: offline!");
        e.key(KeyCode::Char('r'));
        assert!(e.config.settings.texts.is_empty());
    }

    #[test]
    fn popup_fits_any_terminal() {
        for (w, h) in [(100, 32), (20, 4)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| editor().draw(f)).unwrap();
        }
    }
}
