//! The popup for editing alarm limits.

use ratatui::{
    crossterm::event::KeyCode,
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, Clear, Paragraph},
    Frame,
};
use shawk_common::AlertConfig;

const FIELDS: [&str; 5] = ["cpu", "memory", "disk", "over limit for", "offline after"];

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Editing,
    Save,
    Cancel,
}

pub struct Editor {
    pub config: AlertConfig,
    field: usize,
    pub error: Option<String>,
}

impl Editor {
    pub fn new(config: AlertConfig) -> Self {
        Self { config, field: 0, error: None }
    }

    pub fn key(&mut self, key: KeyCode) -> Outcome {
        match key {
            KeyCode::Up | KeyCode::Char('k') => self.field = self.field.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.field = (self.field + 1).min(FIELDS.len() - 1),
            KeyCode::Left | KeyCode::Char('h') => self.step(-1),
            KeyCode::Right | KeyCode::Char('l') => self.step(1),
            KeyCode::Enter => return Outcome::Save,
            KeyCode::Esc | KeyCode::Char('q') => return Outcome::Cancel,
            _ => {}
        }
        Outcome::Editing
    }

    /// Steps the selected value, staying inside what the server accepts.
    fn step(&mut self, direction: i8) {
        let l = &mut self.config.limits;
        let pct = |v: f64| (v + 1.0 * direction as f64).clamp(1.0, 100.0);
        let secs = |v: i64, min: i64| (v + 30 * direction as i64).clamp(min, 86_400);
        match self.field {
            0 => l.cpu_pct = pct(l.cpu_pct),
            1 => l.mem_pct = pct(l.mem_pct),
            2 => l.disk_pct = pct(l.disk_pct),
            3 => l.after_secs = secs(l.after_secs, 0),
            _ => l.offline_secs = secs(l.offline_secs, 30),
        }
    }

    pub fn draw(&self, f: &mut Frame) {
        let l = &self.config.limits;
        let values = [
            format!("{:.0} %", l.cpu_pct),
            format!("{:.0} %", l.mem_pct),
            format!("{:.0} %", l.disk_pct),
            format!("{} s", l.after_secs),
            format!("{} s", l.offline_secs),
        ];
        let mut lines: Vec<Line> = FIELDS
            .iter()
            .zip(values)
            .enumerate()
            .map(|(i, (name, value))| {
                let line = Line::from(format!(" {name:<18}‹ {value:>8} › "));
                if i == self.field {
                    line.style(Style::new().add_modifier(Modifier::REVERSED))
                } else {
                    line
                }
            })
            .collect();
        lines.push(Line::default());
        if !self.config.mail_enabled {
            lines.push(Line::from(" mail is off on the server"));
        }
        if let Some(e) = &self.error {
            lines.push(Line::from(format!(" {e}")));
        }
        lines.push(Line::from(" ←/→ change · enter save · esc cancel").style(Style::new().add_modifier(Modifier::DIM)));

        let area = f.area();
        let [width, height] = [44.min(area.width), (lines.len() as u16 + 2).min(area.height)];
        let popup = Rect::new((area.width - width) / 2, (area.height - height) / 2, width, height);
        let popup = popup.intersection(area);
        f.render_widget(Clear, popup);
        f.render_widget(Paragraph::new(lines).block(Block::bordered().title("alarm limits")), popup);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};
    use shawk_common::AlertLimits;

    fn editor() -> Editor {
        Editor::new(AlertConfig { limits: AlertLimits::default(), mail_enabled: true })
    }

    #[test]
    fn arrows_pick_and_change_a_limit_within_bounds() {
        let mut e = editor();
        e.key(KeyCode::Left);
        e.key(KeyCode::Down);
        for _ in 0..20 {
            e.key(KeyCode::Right);
        }
        for _ in 0..3 {
            e.key(KeyCode::Down);
        }
        for _ in 0..20 {
            e.key(KeyCode::Left);
        }
        let l = e.config.limits;
        assert_eq!((l.cpu_pct, l.mem_pct, l.offline_secs), (89.0, 100.0, 30));
        assert!(l.is_valid());
        assert_eq!(e.key(KeyCode::Enter), Outcome::Save);
        assert_eq!(e.key(KeyCode::Esc), Outcome::Cancel);
    }

    #[test]
    fn popup_fits_any_terminal() {
        for (w, h) in [(100, 32), (20, 4)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| editor().draw(f)).unwrap();
        }
    }
}
