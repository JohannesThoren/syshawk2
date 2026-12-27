use crate::app::{rates, App};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    symbols::Marker,
    text::{Line, Span},
    widgets::{
        canvas::{Canvas, Line as Stroke},
        Block, Gauge, List, ListItem, ListState, Paragraph, Row, Table,
    },
    Frame,
};
use shawk_common::{ProbeStatus, Snapshot};

const DOWN: Color = Color::Cyan;
const UP: Color = Color::Green;

pub fn bytes(n: f64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut n = n;
    let mut i = 0;
    while n >= 1024.0 && i < units.len() - 1 {
        n /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n:.0} B")
    } else {
        format!("{n:.1} {}", units[i])
    }
}

pub fn draw(f: &mut Frame, app: &App) {
    let [body, footer] = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(f.area());
    let [side, main] = Layout::horizontal([Constraint::Length(24), Constraint::Min(0)]).areas(body);
    probe_list(f, side, app);
    detail(f, main, app);
    let hint = Line::from(" ↑/↓ or j/k select · g alarm limits · q quit");
    let line = match &app.error {
        Some(e) => Line::styled(format!(" {e} · q quit"), Style::new().fg(Color::Red)),
        None => hint.style(Style::new().add_modifier(Modifier::DIM)),
    };
    f.render_widget(line, footer);
}

fn probe_list(f: &mut Frame, area: Rect, app: &App) {
    let items = app.probes.iter().map(|p| {
        let (mark, color) = match p.status {
            ProbeStatus::Online => ("✓", Color::Green),
            ProbeStatus::Offline => ("×", Color::Red),
            ProbeStatus::Pending => ("…", Color::Yellow),
        };
        ListItem::new(Line::from(vec![
            Span::styled(format!("{mark} "), Style::new().fg(color)),
            Span::raw(p.name.clone()),
        ]))
    });
    let list = List::new(items)
        .block(Block::bordered().title("shawk"))
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = ListState::default().with_selected(app.selected_index());
    f.render_stateful_widget(list, area, &mut state);
}

fn detail(f: &mut Frame, area: Rect, app: &App) {
    let history = app.history();
    let Some(s) = history.last() else {
        let text = if app.probes.is_empty() { "no probes registered" } else { "no data from this probe yet" };
        f.render_widget(Paragraph::new(text).block(Block::bordered()), area);
        return;
    };
    let [head, gauges, network, processes] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Min(8),
        Constraint::Percentage(30),
    ])
    .areas(area);

    let up = s.uptime_secs;
    f.render_widget(
        Line::from(format!(
            " {} · {} · load {:.2} · up {}d {}h",
            s.hostname, s.cpu.brand, s.load_average.one, up / 86400, up % 86400 / 3600
        )),
        head,
    );
    usage(f, gauges, s);
    net_graph(f, network, app);

    let rows = s.processes.iter().map(|p| {
        Row::new([
            p.name.clone(),
            p.pid.to_string(),
            format!("{:.1}%", p.cpu_usage_pct),
            bytes(p.memory_bytes as f64),
        ])
    });
    let widths = [Constraint::Min(12), Constraint::Length(8), Constraint::Length(7), Constraint::Length(10)];
    let table = Table::new(rows, widths)
        .header(Row::new(["process", "pid", "cpu", "memory"]).style(Style::new().add_modifier(Modifier::DIM)))
        .block(Block::bordered());
    f.render_widget(table, processes);
}

fn usage(f: &mut Frame, area: Rect, s: &Snapshot) {
    let pct = |used: u64, total: u64| if total == 0 { 0.0 } else { used as f64 / total as f64 * 100.0 };
    let disk = s.disks.iter().find(|d| d.mount_point == "/").or(s.disks.first());
    let values = [
        ("cpu", s.cpu.global_usage_pct as f64),
        ("mem", pct(s.memory.used_bytes, s.memory.total_bytes)),
        ("disk", disk.map_or(0.0, |d| pct(d.total_bytes.saturating_sub(d.available_bytes), d.total_bytes))),
    ];
    let areas: [Rect; 3] = Layout::horizontal([Constraint::Ratio(1, 3); 3]).areas(area);
    for ((name, value), area) in values.into_iter().zip(areas) {
        let color = match value {
            v if v >= 90.0 => Color::Red,
            v if v >= 75.0 => Color::Yellow,
            _ => Color::Green,
        };
        let gauge = Gauge::default()
            .block(Block::bordered().title(name))
            .gauge_style(Style::new().fg(color))
            .ratio((value / 100.0).clamp(0.0, 1.0))
            .label(format!("{value:.1}%"));
        f.render_widget(gauge, area);
    }
}

/// Filled graph as in btop: download grows up from the middle, upload down.
fn net_graph(f: &mut Frame, area: Rect, app: &App) {
    let (rx, tx) = rates(app.history());
    let peak = rx.iter().chain(&tx).copied().fold(1.0, f64::max);
    let title = Line::from(vec![
        Span::raw("network "),
        Span::styled(format!("↓ {}/s ", bytes(*rx.last().unwrap_or(&0.0))), Style::new().fg(DOWN)),
        Span::styled(format!("↑ {}/s ", bytes(*tx.last().unwrap_or(&0.0))), Style::new().fg(UP)),
    ]);
    let block = Block::bordered()
        .title(title)
        .title_bottom(format!("top {}/s", bytes(if peak > 1.0 { peak } else { 0.0 })));
    let width = block.inner(area).width as usize;
    let canvas = Canvas::default()
        .block(block)
        .marker(Marker::HalfBlock)
        .x_bounds([0.0, width.saturating_sub(1).max(1) as f64])
        .y_bounds([-peak, peak])
        .paint(move |ctx| {
            // One column per sample, newest at the right edge.
            for (values, sign, color) in [(&rx, 1.0, DOWN), (&tx, -1.0, UP)] {
                for (col, v) in (0..width).rev().zip(values.iter().rev()) {
                    if *v > 0.0 {
                        let x = col as f64;
                        ctx.draw(&Stroke { x1: x, y1: 0.0, x2: x, y2: sign * v, color });
                    }
                }
            }
        });
    f.render_widget(canvas, area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{probe, snap};
    use ratatui::{backend::TestBackend, Terminal};

    fn screen(app: &App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        let buf = t.backend().buffer().clone();
        let mut out = String::new();
        for y in 0..h {
            for x in 0..w {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn shows_probes_usage_network_and_processes() {
        let mut app = App::default();
        for i in 0..40u64 {
            let wave = 500_000 + 400_000 * (i % 8);
            app.update(vec![
                probe("tellus", 1, Some(snap(i as i64 * 5, wave, wave / 3))),
                probe("backup", 2, None),
            ]);
        }
        let s = screen(&app, 100, 32);
        println!("{s}");
        for text in ["tellus", "backup", "cpu", "mem", "disk", "network", "postgres", "quit"] {
            assert!(s.contains(text), "missing {text}");
        }
    }

    #[test]
    fn survives_tiny_terminals_and_no_probes() {
        screen(&App::default(), 20, 5);
        let mut app = App::default();
        app.update(vec![probe("a", 1, Some(snap(0, 1, 1)))]);
        screen(&app, 10, 3);
    }
}
