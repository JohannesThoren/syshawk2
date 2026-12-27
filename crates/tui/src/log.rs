//! The alarm history popup.

use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Clear, Paragraph},
    Frame,
};
use crate::client::Active;
use shawk_common::AlarmEvent;

/// Open alarms on top, history below. `cursor` picks an open alarm, and past
/// the last one it scrolls the history.

pub fn draw(f: &mut Frame, active: &[Active], events: &[AlarmEvent], cursor: usize) {
    let area = f.area();
    let area = Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), area.height.saturating_sub(2));
    let color = |status: &str| match status {
        "critical" => Color::Red,
        "warning" => Color::Yellow,
        _ => Color::Green,
    };
    let mut lines: Vec<Line> = Vec::new();
    for (i, a) in active.iter().enumerate() {
        let taken = a.acked_by.as_ref().map_or(String::new(), |u| format!("  (taken by {u})"));
        let mut style = Style::new().fg(color(&a.status));
        if i == cursor {
            style = style.add_modifier(Modifier::REVERSED);
        }
        lines.push(Line::styled(format!("● {}{taken}", a.message), style));
    }
    if !active.is_empty() {
        lines.push(Line::from("── history"));
    }
    if events.is_empty() {
        lines.push(Line::from("no alarms yet"));
    }
    lines.extend(events.iter().skip(cursor.saturating_sub(active.len())).map(|e| {
        let time = e.time.with_timezone(&chrono::Local).format("%m-%d %H:%M");
        Line::styled(format!("{time}  {}", e.message), Style::new().fg(color(&e.status)))
    }));
    // Keep the picked alarm in view when there are more than fit.
    let inner = usize::from(area.height.saturating_sub(2));
    let top = if cursor < active.len() { (cursor + 1).saturating_sub(inner) } else { 0 };
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lines)
            .scroll((top as u16, 0))
            .block(Block::bordered().title("alarms · ↑/↓ · a acknowledge · esc closes")),
        area,
    );
}
