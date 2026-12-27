//! The alarm history popup.

use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::Line,
    widgets::{Block, Clear, Paragraph},
    Frame,
};
use shawk_common::AlarmEvent;

pub fn draw(f: &mut Frame, events: &[AlarmEvent], scroll: usize) {
    let area = f.area();
    let area = Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), area.height.saturating_sub(2));
    let lines: Vec<Line> = if events.is_empty() {
        vec![Line::from("no alarms yet")]
    } else {
        events
            .iter()
            .skip(scroll)
            .map(|e| {
                let color = match e.status.as_str() {
                    "critical" => Color::Red,
                    "warning" => Color::Yellow,
                    _ => Color::Green,
                };
                let time = e.time.with_timezone(&chrono::Local).format("%m-%d %H:%M");
                Line::styled(format!("{time}  {}", e.message), Style::new().fg(color))
            })
            .collect()
    };
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lines).block(Block::bordered().title("alarm history · ↑/↓ · esc closes")),
        area,
    );
}
