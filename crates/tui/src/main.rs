use anyhow::Context;
use app::App;
use client::Client;
use limits::{Editor, Outcome, Server};
use shawk_common::Range;
use uuid::Uuid;
use ratatui::{
    crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    DefaultTerminal,
};
use std::{
    collections::HashSet,
    io::Write,
    time::{Duration, Instant},
};

mod app;
mod checks;
mod client;
mod limits;
mod log;
mod ui;

#[cfg(test)]
mod fixtures {
    use shawk_common::*;
    use uuid::Uuid;

    pub fn snap(secs: i64, rx: u64, tx: u64) -> Snapshot {
        const G: u64 = 1024 * 1024 * 1024;
        Snapshot {
            hostname: "tellus".into(),
            timestamp: chrono::DateTime::from_timestamp(1_800_000_000 + secs, 0).unwrap(),
            uptime_secs: 1_234_567,
            cpu: CpuInfo { global_usage_pct: 30.0, per_core_usage_pct: vec![], core_count: 4, brand: "N100".into() },
            memory: MemoryInfo { total_bytes: 16 * G, used_bytes: 12 * G, swap_total_bytes: 0, swap_used_bytes: 0 },
            disks: vec![DiskInfo { mount_point: "/".into(), name: "d".into(), total_bytes: 500 * G, available_bytes: 200 * G, file_system: "ext4".into(), is_removable: false }],
            network: vec![NetworkInfo { interface_name: "eth0".into(), bytes_received_total: 9 * G, bytes_transmitted_total: 3 * G, bytes_received_delta: rx, bytes_transmitted_delta: tx }],
            processes: vec![ProcessInfo { pid: 1, name: "postgres".into(), cpu_usage_pct: 3.0, memory_bytes: G, status: "Run".into() }],
            process_names: Vec::new(),
            services: Vec::new(),
            temperatures: Vec::new(),
            load_average: LoadAverage { one: 0.8, five: 0.7, fifteen: 0.6 },
        }
    }

    pub fn probe(name: &str, id: u128, latest: Option<Snapshot>) -> ProbeSummary {
        ProbeSummary {
            id: Uuid::from_u128(id),
            name: name.into(),
            hostname: None,
            status: if latest.is_some() { ProbeStatus::Online } else { ProbeStatus::Pending },
            last_seen: None,
            latest,
            silenced_until: None,
        }
    }
}

const USAGE: &str = "usage: shawk-tui <server_url> [username] [--insecure]";
const REFRESH: Duration = Duration::from_secs(2);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let insecure = args.iter().any(|a| a == "--insecure");
    args.retain(|a| a != "--insecure");
    let url = args.first().filter(|a| !a.starts_with('-')).context(USAGE)?;
    let url = client::check_url(url, insecure)?;
    let username = match args.get(1) {
        Some(u) => u.clone(),
        None => {
            print!("username: ");
            std::io::stdout().flush()?;
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            line.trim().to_string()
        }
    };
    let password = rpassword::prompt_password("password: ")?;
    let client = Client::login(url, &username, &password).await?;
    drop(password);

    let terminal = ratatui::init();
    let result = run(terminal, &client).await;
    ratatui::restore();
    client.logout().await;
    result
}

async fn run(mut terminal: DefaultTerminal, client: &Client) -> anyhow::Result<()> {
    let mut app = App::default();
    let mut loaded = HashSet::new();
    let mut next_refresh = Instant::now();
    let mut editor: Option<Editor> = None;
    // The alarm popup: open alarms, history and the cursor.
    let mut history: Option<(Vec<client::Active>, Vec<shawk_common::AlarmEvent>, usize)> = None;
    let mut checks: Option<(checks::Checks, Instant)> = None;
    // What `app.trend` holds, and when it was fetched.
    let mut fetched: Option<(Uuid, Range, Instant)> = None;
    loop {
        if Instant::now() >= next_refresh {
            match client.probes().await {
                Ok(probes) => {
                    app.update(probes);
                    app.error = None;
                }
                Err(e) => app.error = Some(e.to_string()),
            }
            next_refresh = Instant::now() + REFRESH;
        }
        // Stored history, fetched once per probe when it is first shown.
        if let Some(id) = app.selected_probe().map(|p| p.id) {
            if !loaded.contains(&id) {
                if let Ok(older) = client.history(id).await {
                    app.backfill(id, older);
                    loaded.insert(id);
                }
            }
        }
        if let (Some(id), Some(range)) = (app.selected_probe().map(|p| p.id), app.range) {
            let current = fetched.is_some_and(|(i, r, at)| {
                (i, r) == (id, range) && at.elapsed() < Duration::from_secs(60)
            });
            if !current {
                match client.trend(id, range).await {
                    Ok(points) => app.trend = points,
                    Err(e) => {
                        app.trend.clear();
                        app.error = Some(e.to_string());
                    }
                }
                fetched = Some((id, range, Instant::now()));
            }
        }
        // The open checks popup follows the server.
        if let Some((open, fetched_at)) = &mut checks {
            if fetched_at.elapsed() >= REFRESH {
                match client.checks().await {
                    Ok(items) => open.set(items),
                    Err(e) => open.error = Some(e.to_string()),
                }
                *fetched_at = Instant::now();
            }
        }
        terminal.draw(|f| {
            ui::draw(f, &app);
            if let Some(editor) = &editor {
                editor.draw(f);
            }
            if let Some((active, events, cursor)) = &history {
                log::draw(f, active, events, *cursor);
            }
            if let Some((open, _)) = &checks {
                open.draw(f);
            }
        })?;

        if event::poll(Duration::from_millis(200))? {
            let Event::Key(key) = event::read()? else { continue };
            if key.kind != KeyEventKind::Press {
                continue;
            }
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                return Ok(());
            }
            // While the popup is open it gets every key.
            if let Some(open) = &mut editor {
                match open.key(key.code) {
                    Outcome::Editing => {}
                    Outcome::Cancel => editor = None,
                    Outcome::Test => {
                        open.error = Some(match client.test_alerts().await {
                            Ok(sent) if sent.is_empty() => "no mail or webhook is set up".into(),
                            Ok(sent) => sent
                                .iter()
                                .map(|t| format!("{}: {}", t.channel, t.error.as_deref().unwrap_or("sent")))
                                .collect::<Vec<_>>()
                                .join(" · "),
                            Err(e) => e.to_string(),
                        })
                    }
                    Outcome::Save => match client.save_alerts(&open.config.settings).await {
                        Ok(()) => editor = None,
                        Err(e) => open.error = Some(e.to_string()),
                    },
                }
                continue;
            }
            if let Some((active, events, cursor)) = &mut history {
                let last = (active.len() + events.len()).saturating_sub(1);
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => *cursor = cursor.saturating_sub(1),
                    KeyCode::Down | KeyCode::Char('j') => *cursor = (*cursor + 1).min(last),
                    KeyCode::Char('a') => {
                        if let Some(alarm) = active.get(*cursor) {
                            if let Err(e) = client.ack(alarm).await {
                                app.error = Some(e.to_string());
                            }
                            // Show who has it now.
                            if let Ok(fresh) = client.active_alarms().await {
                                *active = fresh;
                            }
                            if let Ok(fresh) = client.alarm_history().await {
                                *events = fresh;
                            }
                        }
                    }
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('l') => history = None,
                    _ => {}
                }
                continue;
            }
            if let Some((open, fetched_at)) = &mut checks {
                let done = match open.key(key.code) {
                    checks::Outcome::Stay => continue,
                    checks::Outcome::Close => {
                        checks = None;
                        continue;
                    }
                    checks::Outcome::Add { name, kind, target } => {
                        client.add_check(&name, kind, &target).await
                    }
                    checks::Outcome::Remove(id) => client.remove_check(id).await,
                };
                match done {
                    Ok(()) => *fetched_at = Instant::now() - REFRESH,
                    Err(e) => open.error = Some(e.to_string()),
                }
                continue;
            }
            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                KeyCode::Char('g') => match client.alerts().await {
                    Ok(config) => {
                        editor = Some(Editor::new(config, app.probes.iter().map(Server::from).collect()))
                    }
                    Err(e) => app.error = Some(e.to_string()),
                },
                KeyCode::Char('t') => app.next_range(),
                // One hour, or end a running silence.
                KeyCode::Char('s') => {
                    let chosen = app.selected_probe().map(|p| (p.id, p.silenced_until.is_some()));
                    if let Some((id, silenced)) = chosen {
                        match client.silence(id, if silenced { 0 } else { 60 }).await {
                            Ok(()) => next_refresh = Instant::now(),
                            Err(e) => app.error = Some(e.to_string()),
                        }
                    }
                }
                KeyCode::Char('c') => match client.checks().await {
                    Ok(items) => {
                        let mut open = checks::Checks::default();
                        open.ping_base = client.ping_url("");
                        open.set(items);
                        checks = Some((open, Instant::now()));
                    }
                    Err(e) => app.error = Some(e.to_string()),
                },
                KeyCode::Char('l') => match (client.active_alarms().await, client.alarm_history().await) {
                    (Ok(active), Ok(events)) => history = Some((active, events, 0)),
                    (Err(e), _) | (_, Err(e)) => app.error = Some(e.to_string()),
                },
                KeyCode::Up | KeyCode::Char('k') => app.select(-1),
                KeyCode::Down | KeyCode::Char('j') => app.select(1),
                _ => {}
            }
        }
    }
}
