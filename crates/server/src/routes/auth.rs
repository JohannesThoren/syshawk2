use crate::{login_limit::client_ip, state::AppState, system_auth};
use axum::{
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use axum_extra::extract::{
    cookie::{Cookie, SameSite},
    CookieJar,
};
use serde::{Deserialize, Serialize};
use std::{net::SocketAddr, sync::Arc, time::Instant};
use time::Duration as TimeDuration;

use crate::session::SESSION_COOKIE;

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct MeResponse {
    pub username: String,
}

fn session_cookie(token: String) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE, token))
        .path("/")
        .http_only(true)
        .secure(true)
        .same_site(SameSite::Lax)
        .max_age(TimeDuration::hours(12))
        .build()
}

pub async fn login(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(req): Json<LoginRequest>,
) -> Result<(CookieJar, Json<MeResponse>), StatusCode> {
    let username = req.username.trim().to_string();
    if username.is_empty() || req.password.is_empty() {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let ip = client_ip(peer.ip(), &headers, &state.trusted_proxies);
    // Linux usernames are short; don't store or log arbitrarily long input.
    if username.len() > 64 {
        return Err(StatusCode::UNAUTHORIZED);
    }
    if !state.login_limiter.try_acquire(&username, ip, Instant::now()) {
        tracing::warn!(user = ?username, %ip, "login blocked: too many attempts");
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }

    // Run blocking PAM/NSS calls off the async runtime.
    let check_username = username.clone();
    let password = req.password.clone();
    let group = state.required_group.clone();
    let authorized = tokio::task::spawn_blocking(move || {
        system_auth::verify_password(&check_username, &password)
            && system_auth::is_member_of(&check_username, &group)
    })
    .await
    .unwrap_or(false);

    if !authorized {
        tracing::warn!(user = ?username, %ip, "login failed");
        return Err(StatusCode::UNAUTHORIZED);
    }

    state.login_limiter.succeeded(&username, ip);

    let token = state.sessions.create(&username);
    let cookie = session_cookie(token);

    Ok((jar.add(cookie), Json(MeResponse { username })))
}

pub async fn logout(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
) -> (CookieJar, StatusCode) {
    if let Some(cookie) = jar.get(SESSION_COOKIE) {
        state.sessions.revoke(cookie.value());
    }
    (jar.remove(Cookie::build(SESSION_COOKIE).path("/")), StatusCode::NO_CONTENT)
}

pub async fn me(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
) -> Result<Json<MeResponse>, StatusCode> {
    let token = jar.get(SESSION_COOKIE).map(|c| c.value().to_string());
    let username = token
        .and_then(|t| state.sessions.validate(&t))
        .ok_or(StatusCode::UNAUTHORIZED)?;
    Ok(Json(MeResponse { username }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_cookie_is_locked_down() {
        let c = session_cookie("t".into());
        assert_eq!(
            (c.secure(), c.http_only(), c.same_site()),
            (Some(true), Some(true), Some(SameSite::Lax))
        );
    }
}
