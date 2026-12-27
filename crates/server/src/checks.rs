//! HTTP, TCP and certificate checks, run from the server.

use crate::state::AppState;
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

pub const MAX_CHECKS: usize = 100;
const EVERY_SECS: i64 = 60;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Check {
    pub id: Uuid,
    pub name: String,
    /// "http", "tcp" or "job".
    pub kind: String,
    /// For a job: how often it should ping, like "25h".
    pub target: String,
    /// Secret part of a job's ping address.
    pub token: Option<String>,
    pub last_ping: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckResult {
    pub ok: bool,
    pub detail: String,
    /// Days left on the certificate, for HTTPS.
    pub cert_days: Option<i64>,
    /// In a row; one hiccup is not an alarm.
    pub failures: u32,
    pub at: DateTime<Utc>,
}

/// "30m", "25h" or "7d", at least a minute and at most a year.
pub fn period_secs(text: &str) -> Option<i64> {
    let unit = match text.chars().last()? {
        'm' => 60,
        'h' => 3600,
        'd' => 86_400,
        _ => return None,
    };
    let number = &text[..text.len() - 1];
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let secs = number.parse::<i64>().ok()?.checked_mul(unit)?;
    (60..=366 * 86_400).contains(&secs).then_some(secs)
}

/// A job's state follows from when it last pinged.
fn job_result(check: &Check, now: DateTime<Utc>) -> CheckResult {
    let since = (now - check.last_ping.unwrap_or(check.created_at)).num_seconds();
    let ok = period_secs(&check.target).is_some_and(|p| since <= p);
    let detail = match check.last_ping {
        _ if !ok => check.target.clone(),
        None => "waiting for the first ping".into(),
        Some(_) => format!("pinged {} min ago", since / 60),
    };
    // Late is late: no second chance needed, unlike a call that may hiccup.
    CheckResult { ok, detail, cert_days: None, failures: if ok { 0 } else { 2 }, at: now }
}

/// An http(s) URL, host:port, or a job's period.
pub fn valid_target(kind: &str, target: &str) -> bool {
    if target.len() > 500 || target.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    match kind {
        "http" => reqwest::Url::parse(target)
            .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some()),
        "tcp" => target
            .rsplit_once(':')
            .is_some_and(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok_and(|p| p > 0)),
        "job" => period_secs(target).is_some(),
        _ => false,
    }
}

fn days_left(der: &[u8]) -> Option<i64> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    Some((cert.validity().not_after.timestamp() - Utc::now().timestamp()).div_euclid(86_400))
}

/// The last link of the error chain says what actually went wrong.
fn reason(e: &dyn std::error::Error) -> String {
    let mut last = e;
    while let Some(next) = last.source() {
        last = next;
    }
    last.to_string().chars().take(200).collect()
}

/// (ok, detail, days left on the certificate)
async fn probe(http: &reqwest::Client, kind: &str, target: &str) -> (bool, String, Option<i64>) {
    if kind == "tcp" {
        let connect = tokio::net::TcpStream::connect(target);
        return match tokio::time::timeout(Duration::from_secs(10), connect).await {
            Ok(Ok(_)) => (true, "port open".into(), None),
            Ok(Err(e)) => (false, reason(&e), None),
            Err(_) => (false, "timed out".into(), None),
        };
    }
    match http.get(target).send().await {
        Ok(res) => {
            let days = res
                .extensions()
                .get::<reqwest::tls::TlsInfo>()
                .and_then(|t| t.peer_certificate())
                .and_then(days_left);
            let status = res.status();
            (status.as_u16() < 400, format!("HTTP {}", status.as_u16()), days)
        }
        // The URL may hold a token, so it stays out of messages.
        Err(e) => {
            let e = e.without_url();
            let detail = if e.is_timeout() { "timed out".into() } else { reason(&e) };
            (false, detail, None)
        }
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        // A redirect counts as an answer and is not followed.
        .redirect(reqwest::redirect::Policy::none())
        // A new connection each time, or a broken listener would go unnoticed.
        .pool_max_idle_per_host(0)
        .tls_info(true)
        .build()
        .expect("static client settings")
}

pub async fn list(pool: &sqlx::PgPool) -> sqlx::Result<Vec<Check>> {
    sqlx::query_as("SELECT id, name, kind, target, token, last_ping, created_at FROM checks ORDER BY name")
        .fetch_all(pool)
        .await
}

pub async fn run(state: Arc<AppState>) {
    let http = client();
    let mut interval = tokio::time::interval(Duration::from_secs(5));
    loop {
        interval.tick().await;
        let checks = match list(&state.pool).await {
            Ok(checks) => checks,
            Err(e) => {
                tracing::error!(error = %e, "could not load checks");
                continue;
            }
        };
        let now = Utc::now();
        let (jobs, checks): (Vec<Check>, Vec<Check>) = checks.into_iter().partition(|c| c.kind == "job");
        {
            let mut results = state.check_results.write().unwrap();
            results.retain(|id, _| jobs.iter().chain(&checks).any(|c| c.id == *id));
            results.extend(jobs.iter().map(|j| (j.id, job_result(j, now))));
        }
        let due: Vec<Check> = {
            let results = state.check_results.read().unwrap();
            checks
                .into_iter()
                .filter(|c| results.get(&c.id).map_or(true, |r| (now - r.at).num_seconds() >= EVERY_SECS))
                .collect()
        };
        let mut running = tokio::task::JoinSet::new();
        for check in due {
            let http = http.clone();
            running.spawn(async move { (check.id, probe(&http, &check.kind, &check.target).await) });
        }
        while let Some(Ok((id, (ok, detail, cert_days)))) = running.join_next().await {
            let mut results = state.check_results.write().unwrap();
            let failures = if ok { 0 } else { results.get(&id).map_or(0, |r| r.failures) + 1 };
            // Keep the last known expiry while the site does not answer.
            let cert_days = cert_days.or_else(|| results.get(&id).and_then(|r| r.cert_days));
            results.insert(id, CheckResult { ok, detail, cert_days, failures, at: Utc::now() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sensible_targets_are_accepted() {
        assert!(valid_target("http", "https://example.com/health"));
        assert!(valid_target("tcp", "tellus.local:5432"));
        assert!(valid_target("tcp", "[::1]:22"));
        for (kind, target) in [("http", "file:///etc/passwd"), ("http", "example.com"), ("tcp", "host"), ("tcp", ":80"), ("tcp", "h:0"), ("ping", "h:1")] {
            assert!(!valid_target(kind, target), "{kind} {target}");
        }
    }

    #[test]
    fn a_job_is_late_when_its_period_has_passed_without_a_ping() {
        assert_eq!((period_secs("30m"), period_secs("25h"), period_secs("7d")), (Some(1800), Some(90_000), Some(604_800)));
        for bad in ["", "h", "25", "0m", "-1h", "+1h", "9999999999999999999d", "400d", "1é"] {
            assert!(period_secs(bad).is_none(), "{bad}");
        }
        let at = |s| DateTime::from_timestamp(s, 0).unwrap();
        let mut job = Check {
            id: Uuid::nil(), name: "n".into(), kind: "job".into(), target: "1h".into(),
            token: None, last_ping: None, created_at: at(0),
        };
        assert!(job_result(&job, at(3600)).ok);
        assert!(!job_result(&job, at(3601)).ok);
        job.last_ping = Some(at(3601));
        assert!(job_result(&job, at(3700)).ok);
    }

    #[tokio::test]
    async fn tells_an_open_port_from_a_closed_one() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let http = client();
        assert!(probe(&http, "tcp", &addr).await.0);
        drop(listener);
        assert!(!probe(&http, "tcp", &addr).await.0);
    }
}
