use anyhow::{bail, Context, Result};
use reqwest::{header, StatusCode, Url};
use shawk_common::{AlertConfig, AlertSettings, ProbeSummary, Range, Snapshot, TrendPoint};
use std::time::Duration;
use uuid::Uuid;

/// Refuses to send a password over plain HTTP to anything but this machine.
pub fn check_url(url: &str, insecure: bool) -> Result<Url> {
    let url = Url::parse(url).context("not a valid URL")?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    match url.scheme() {
        "https" => Ok(url),
        "http" if local || insecure => Ok(url),
        "http" => bail!("refusing plain HTTP to a remote host: use https, an SSH tunnel, or --insecure"),
        _ => bail!("the URL must start with http:// or https://"),
    }
}

fn session_cookie(set_cookie: &str) -> Option<String> {
    let pair = set_cookie.split(';').next()?.trim();
    pair.starts_with("shawk_session=").then(|| pair.to_string())
}

#[derive(Debug, serde::Deserialize)]
pub struct CheckResult {
    pub ok: bool,
    pub detail: String,
    pub cert_days: Option<i64>,
}

#[derive(Debug, serde::Deserialize)]
pub struct CheckView {
    pub id: Uuid,
    pub name: String,
    pub target: String,
    /// For jobs: the secret part of the ping address.
    pub token: Option<String>,
    pub result: Option<CheckResult>,
}

#[derive(serde::Deserialize)]
pub struct Active {
    pub server_id: Uuid,
    pub alarm: String,
    pub status: String,
    pub message: String,
    pub acked_by: Option<String>,
}

#[derive(serde::Deserialize)]
pub struct Tested {
    pub channel: String,
    pub error: Option<String>,
}

pub struct Client {
    http: reqwest::Client,
    base: String,
    cookie: String,
}

impl Client {
    pub async fn login(url: Url, username: &str, password: &str) -> Result<Self> {
        // No redirects: the password and cookie only go where the user pointed.
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let base = url.as_str().trim_end_matches('/').to_string();
        let res = http
            .post(format!("{base}/api/auth/login"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(serde_json::json!({ "username": username, "password": password }).to_string())
            .send()
            .await
            .context("could not reach the server")?;
        match res.status() {
            s if s.is_success() => {}
            StatusCode::UNAUTHORIZED => bail!("wrong username or password"),
            StatusCode::TOO_MANY_REQUESTS => bail!("too many attempts, wait 15 minutes"),
            s => bail!("login failed: {s}"),
        }
        let cookie = res
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .find_map(|v| session_cookie(v.to_str().ok()?))
            .context("the server sent no session cookie")?;
        Ok(Self { http, base, cookie })
    }

    async fn get<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        let res = self
            .http
            .get(format!("{}{path}", self.base))
            .header(header::COOKIE, &self.cookie)
            .send()
            .await?;
        if res.status() == StatusCode::UNAUTHORIZED {
            bail!("session expired, restart to log in again");
        }
        Ok(res.error_for_status()?.json().await?)
    }

    pub async fn probes(&self) -> Result<Vec<ProbeSummary>> {
        self.get("/api/probes").await
    }

    pub async fn history(&self, id: Uuid) -> Result<Vec<Snapshot>> {
        self.get(&format!("/api/probes/{id}/history")).await
    }

    pub async fn trend(&self, id: Uuid, range: Range) -> Result<Vec<TrendPoint>> {
        self.get(&format!("/api/probes/{id}/trend?range={}", range.label())).await
    }

    pub async fn alarm_history(&self) -> Result<Vec<shawk_common::AlarmEvent>> {
        self.get("/api/alerts/history").await
    }

    /// 0 minutes ends the silence.
    pub async fn silence(&self, id: Uuid, minutes: u32) -> Result<()> {
        let res = self
            .http
            .put(format!("{}/api/dashboard/probes/{id}/silence", self.base))
            .header(header::COOKIE, &self.cookie)
            .json(&serde_json::json!({ "minutes": minutes }))
            .send()
            .await?;
        anyhow::ensure!(res.status().is_success(), "could not silence: {}", res.status());
        Ok(())
    }

    pub fn ping_url(&self, token: &str) -> String {
        format!("{}/api/ping/{token}", self.base)
    }

    pub async fn active_alarms(&self) -> Result<Vec<Active>> {
        self.get("/api/alerts/active").await
    }

    pub async fn ack(&self, alarm: &Active) -> Result<()> {
        let body = serde_json::json!({ "server_id": alarm.server_id, "alarm": alarm.alarm });
        let req = self.http.post(format!("{}/api/alerts/ack", self.base)).json(&body);
        let res = req.header(header::COOKIE, &self.cookie).send().await?;
        anyhow::ensure!(res.status().is_success(), "not acknowledged: {}", res.status());
        Ok(())
    }

    pub async fn checks(&self) -> Result<Vec<CheckView>> {
        self.get("/api/checks").await
    }

    pub async fn add_check(&self, name: &str, kind: &str, target: &str) -> Result<()> {
        let body = serde_json::json!({ "name": name, "kind": kind, "target": target });
        let req = self.http.post(format!("{}/api/checks", self.base)).json(&body);
        let res = req.header(header::COOKIE, &self.cookie).send().await?;
        anyhow::ensure!(res.status().is_success(), "not added: {}", res.status());
        Ok(())
    }

    pub async fn remove_check(&self, id: Uuid) -> Result<()> {
        let req = self.http.delete(format!("{}/api/checks/{id}", self.base));
        let res = req.header(header::COOKIE, &self.cookie).send().await?;
        anyhow::ensure!(res.status().is_success(), "not removed: {}", res.status());
        Ok(())
    }

    pub async fn test_alerts(&self) -> Result<Vec<Tested>> {
        let req = self.http.post(format!("{}/api/alerts/test", self.base));
        // Both channels have 10 s of their own on the server.
        let req = req.header(header::COOKIE, &self.cookie).timeout(Duration::from_secs(30));
        Ok(req.send().await?.error_for_status()?.json().await?)
    }

    pub async fn alerts(&self) -> Result<AlertConfig> {
        self.get("/api/alerts").await
    }

    pub async fn save_alerts(&self, settings: &AlertSettings) -> Result<()> {
        let res = self
            .http
            .put(format!("{}/api/alerts", self.base))
            .header(header::COOKIE, &self.cookie)
            .json(settings)
            .send()
            .await?;
        if res.status() == StatusCode::UNAUTHORIZED {
            bail!("session expired, restart to log in again");
        }
        res.error_for_status()?;
        Ok(())
    }

    pub async fn logout(&self) {
        let _ = self
            .http
            .post(format!("{}/api/auth/logout", self.base))
            .header(header::COOKIE, &self.cookie)
            .send()
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_is_not_sent_in_clear_text_to_remote_hosts() {
        assert!(check_url("https://monitor.example", false).is_ok());
        assert!(check_url("http://localhost:8088", false).is_ok());
        assert!(check_url("http://127.0.0.1:8088/", false).is_ok());
        assert!(check_url("http://10.0.0.2:8088", false).is_err());
        assert!(check_url("http://localhost.evil.example", false).is_err());
        assert!(check_url("http://localhost:1@evil.example", false).is_err());
        assert!(check_url("http://10.0.0.2:8088", true).is_ok());
        assert!(check_url("ftp://host", true).is_err());
    }

    #[test]
    fn session_cookie_is_taken_from_set_cookie() {
        assert_eq!(
            session_cookie("shawk_session=abc; HttpOnly; Secure; Path=/"),
            Some("shawk_session=abc".to_string())
        );
        assert_eq!(session_cookie("other=1"), None);
    }
}
