//! The popup that lists, adds and removes checks.

use crate::client::CheckView;
use ratatui::{
    crossterm::event::KeyCode,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Clear, Paragraph, Wrap},
    Frame,
};
use uuid::Uuid;

#[derive(Default)]
pub struct Checks {
    pub items: Vec<CheckView>,
    pub row: usize,
    /// "name target" being written.
    typing: Option<String>,
    /// The check that one more `d` removes.
    doomed: Option<Uuid>,
    pub error: Option<String>,
    /// Where the server is, to show ping addresses.
    pub ping_base: String,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Stay,
    Close,
    Add { name: String, kind: &'static str, target: String },
    Remove(Uuid),
}

/// The target is the last word, so names may hold spaces.
fn parse(text: &str) -> Option<Outcome> {
    let (name, target) = text.trim().rsplit_once(' ')?;
    let period = target.strip_suffix(['m', 'h', 'd']).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let kind = if target.starts_with("http://") || target.starts_with("https://") {
        "http"
    } else if period {
        "job"
    } else {
        "tcp"
    };
    Some(Outcome::Add { name: name.trim().to_string(), kind, target: target.to_string() })
}

impl Checks {
    pub fn set(&mut self, items: Vec<CheckView>) {
        self.row = self.row.min(items.len().saturating_sub(1));
        self.items = items;
    }

    pub fn key(&mut self, key: KeyCode) -> Outcome {
        if let Some(text) = &mut self.typing {
            match key {
                KeyCode::Esc => self.typing = None,
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Char(c) if text.len() < 560 => text.push(c),
                KeyCode::Enter => match parse(text) {
                    Some(add) => {
                        self.typing = None;
                        self.error = None;
                        return add;
                    }
                    None => self.error = Some("write a name, a space and a URL or host:port".into()),
                },
                _ => {}
            }
            return Outcome::Stay;
        }
        let doomed = self.doomed.take();
        match key {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('c') => return Outcome::Close,
            KeyCode::Up | KeyCode::Char('k') => self.row = self.row.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => {
                self.row = (self.row + 1).min(self.items.len().saturating_sub(1))
            }
            KeyCode::Char('a') => self.typing = Some(String::new()),
            KeyCode::Char('d') => {
                if let Some(check) = self.items.get(self.row) {
                    if doomed == Some(check.id) {
                        return Outcome::Remove(check.id);
                    }
                    self.doomed = Some(check.id);
                }
            }
            _ => {}
        }
        Outcome::Stay
    }

    pub fn draw(&self, f: &mut Frame) {
        let area = f.area();
        let area = Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), area.height.saturating_sub(2));
        let dim = Style::new().add_modifier(Modifier::DIM);
        let mut lines: Vec<Line> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let (mark, color, detail) = match &c.result {
                    None => ("…", Color::Gray, "not run yet".to_string()),
                    Some(r) => {
                        let cert = r.cert_days.map_or(String::new(), |d| format!(" · cert {d} d"));
                        let (mark, color) = if r.ok { ("✓", Color::Green) } else { ("✗", Color::Red) };
                        let late = c.token.is_some() && !r.ok;
                        let detail = if late { "no ping in time, expected every" } else { &r.detail };
                        (mark, color, format!("{detail}{cert}"))
                    }
                };
                let mut style = Style::new().fg(color);
                if i == self.row {
                    style = style.add_modifier(Modifier::REVERSED);
                }
                Line::styled(format!(" {mark} {}  {detail}  {}", c.name, c.target), style)
            })
            .collect();
        if lines.is_empty() {
            lines.push(Line::from(" no checks yet, press a"));
        }
        lines.push(Line::default());
        // Too long for the list, so the selected job's address goes below it.
        if let Some(token) = self.items.get(self.row).and_then(|c| c.token.as_ref()) {
            lines.push(Line::from(format!(" ping: {}{token}", self.ping_base)));
        }
        if let Some(e) = &self.error {
            lines.push(Line::from(format!(" {e}")));
        }
        if self.doomed.is_some() {
            lines.push(Line::from(" press d again to remove"));
        }
        match &self.typing {
            Some(text) => {
                lines.push(Line::from(format!(" name and URL, host:port or 25h: {text}_")));
                lines.push(Line::styled(" enter add · esc cancel", dim));
            }
            None => lines.push(Line::styled(" a add · d remove · ↑/↓ · esc close", dim)),
        }
        // Keep the selected row, or what is being typed, in view.
        let inner = usize::from(area.height.saturating_sub(2));
        let focus = if self.typing.is_some() { lines.len() } else { self.row + 1 };
        let scroll = focus.saturating_sub(inner) as u16;
        f.render_widget(Clear, area);
        f.render_widget(
            Paragraph::new(lines).wrap(Wrap { trim: false }).scroll((scroll, 0)).block(Block::bordered().title("checks")),
            area,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_by_url_or_port_and_removes_only_after_asking() {
        let mut c = Checks::default();
        c.key(KeyCode::Char('a'));
        for ch in "old api https://a.example/health".chars() {
            c.key(KeyCode::Char(ch));
        }
        assert_eq!(
            c.key(KeyCode::Enter),
            Outcome::Add { name: "old api".into(), kind: "http", target: "https://a.example/health".into() }
        );
        assert!(matches!(parse("db tellus:5432"), Some(Outcome::Add { kind: "tcp", .. })));
        assert!(matches!(parse("nightly backup 25h"), Some(Outcome::Add { kind: "job", .. })));
        assert!(parse("onlyoneword").is_none());
        let id = Uuid::from_u128(7);
        c.set(vec![CheckView { id, name: "x".into(), target: "h:1".into(), token: None, result: None }]);
        assert_eq!(c.key(KeyCode::Char('d')), Outcome::Stay);
        c.key(KeyCode::Down);
        assert_eq!(c.key(KeyCode::Char('d')), Outcome::Stay);
        assert_eq!(c.key(KeyCode::Char('d')), Outcome::Remove(id));
    }
}
