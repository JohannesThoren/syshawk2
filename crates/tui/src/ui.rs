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
use shawk_common::{ProbeStatus, Range, Snapshot, TrendValues};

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
    let hint = Line::from(" ↑/↓ select · t history · g alarms · q quit");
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
    if let Some(range) = app.range {
        return trends(f, area, app, range);
    }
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

/// The 24 h, 7 d and 30 d views.
fn trends(f: &mut Frame, area: Rect, app: &App, range: Range) {
    let name = app.selected_probe().map_or("", |p| p.name.as_str());
    let [head, cpu, mem, disk, network] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Ratio(1, 5),
        Constraint::Ratio(1, 5),
        Constraint::Ratio(1, 5),
        Constraint::Min(6),
    ])
    .areas(area);
    let empty = app.trend.iter().all(|p| p.values.cpu.is_none());
    let note = if empty { " · no history yet" } else { "" };
    f.render_widget(Line::from(format!(" {name} · last {}{note}", range.label())), head);

    let series = |pick: fn(&TrendValues) -> Option<f64>| -> Vec<f64> {
        app.trend.iter().map(|p| pick(&p.values).unwrap_or(0.0)).collect()
    };
    let lows = |pick: fn(&TrendValues) -> Option<f64>| -> Vec<f64> {
        app.trend.iter().map(|p| pick(&p.low).unwrap_or(0.0)).collect()
    };
    let top = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
    // One value per column, inside the border.
    let width = area.width.saturating_sub(2) as usize;
    for (area, title, pick, color) in [
        (cpu, "cpu", (|v| v.cpu) as fn(&TrendValues) -> Option<f64>, Color::Green),
        (mem, "mem", |v| v.mem, Color::Yellow),
        (disk, "disk", |v| v.disk, Color::Magenta),
    ] {
        let peaks = series(pick);
        let block = Block::bordered().title(format!("{title} · top {:.0}%", top(&peaks)));
        let line = swing(&lows(pick), &peaks, width);
        filled(f, area, block, 0.0, 100.0, vec![(line, 1.0, color)]);
    }
    let (rx, tx) = (series(|v| v.rx), series(|v| v.tx));
    let peak = top(&rx).max(top(&tx)).max(1.0);
    let block = Block::bordered().title(Line::from(vec![
        Span::raw("network "),
        Span::styled(format!("↓ top {}/s ", bytes(top(&rx))), Style::new().fg(DOWN)),
        Span::styled(format!("↑ top {}/s", bytes(top(&tx))), Style::new().fg(UP)),
    ]));
    let down = swing(&lows(|v| v.rx), &rx, width);
    let up = swing(&lows(|v| v.tx), &tx, width);
    filled(f, network, block, -peak, peak, vec![(down, 1.0, DOWN), (up, -1.0, UP)]);
}

/// History columns alternate between the highest and the lowest value of their
/// period, so the graph shows the whole swing instead of a smooth outline.
fn swing(low: &[f64], high: &[f64], width: usize) -> Vec<f64> {
    if high.is_empty() {
        return Vec::new();
    }
    (0..width)
        .map(|col| {
            let from = col * high.len() / width;
            let to = ((col + 1) * high.len() / width).max(from + 1);
            if col % 2 == 0 {
                high[from..to].iter().copied().fold(0.0, f64::max)
            } else {
                low[from..to].iter().copied().fold(f64::INFINITY, f64::min)
            }
        })
        .collect()
}

/// Fills the whole width with the series, keeping the highest value per column
/// so that spikes survive a narrow terminal.
fn filled(
    f: &mut Frame,
    area: Rect,
    block: Block,
    low: f64,
    high: f64,
    series: Vec<(Vec<f64>, f64, Color)>,
) {
    let width = block.inner(area).width as usize;
    let canvas = Canvas::default()
        .block(block)
        .marker(Marker::HalfBlock)
        .x_bounds([0.0, width.saturating_sub(1).max(1) as f64])
        .y_bounds([low, high])
        .paint(move |ctx| {
            for (values, sign, color) in &series {
                for (col, v) in columns(values, width).into_iter().enumerate() {
                    if v > 0.0 {
                        let x = col as f64;
                        ctx.draw(&Stroke { x1: x, y1: 0.0, x2: x, y2: sign * v, color: *color });
                    }
                }
            }
        });
    f.render_widget(canvas, area);
}

fn columns(values: &[f64], width: usize) -> Vec<f64> {
    let n = values.len();
    if n == 0 {
        return Vec::new();
    }
    (0..width)
        .map(|c| {
            let from = c * n / width;
            let to = ((c + 1) * n / width).clamp(from + 1, n);
            values[from..to].iter().copied().fold(0.0, f64::max)
        })
        .collect()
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
    fn cycles_through_history_ranges() {
        let mut app = App::default();
        app.update(vec![probe("tellus", 1, Some(snap(0, 10, 5)))]);
        app.next_range();
        app.trend = vec![shawk_common::TrendPoint {
            time: chrono::Utc::now(),
            values: TrendValues { cpu: Some(81.0), ..Default::default() },
            low: TrendValues::default(),
        }];
        let s = screen(&app, 80, 24);
        assert!(s.contains("last 24h") && s.contains("cpu · top 81%"), "{s}");
        app.next_range();
        assert!(screen(&app, 80, 24).contains("last 7d · no history yet"));
        app.next_range();
        app.next_range();
        assert_eq!(app.range, None);
        assert_eq!(columns(&[1.0, 9.0, 2.0, 3.0], 2), [9.0, 3.0]);
        assert_eq!(columns(&[1.0, 2.0], 4), [1.0, 1.0, 2.0, 2.0]);
        assert_eq!(swing(&[1.0, 2.0], &[8.0, 9.0], 4), [8.0, 1.0, 9.0, 2.0]);
        assert_eq!(swing(&[1.0, 2.0, 3.0, 4.0], &[5.0, 6.0, 7.0, 8.0], 2), [6.0, 3.0]);
    }

    #[test]
    fn survives_tiny_terminals_and_no_probes() {
        screen(&App::default(), 20, 5);
        let mut app = App::default();
        app.update(vec![probe("a", 1, Some(snap(0, 1, 1)))]);
        screen(&app, 10, 3);
    }
}
