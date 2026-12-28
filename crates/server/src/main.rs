mod alerts;
mod auth;
mod checks;
mod heartbeat;
mod db;
mod login_limit;
mod middleware;
mod offline_sweep;
mod origin;
mod rollup;
mod routes;
mod session;
mod state;
mod users;

use axum::{
    http::Method,
    middleware::from_fn_with_state,
    routing::{delete, get, post, put},
    Router,
};
use sqlx::postgres::PgPoolOptions;
use state::AppState;
use std::sync::Arc;
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    trace::TraceLayer,
};
use tracing::info;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://shawk:shawk@localhost:5432/shawk".to_string());
    // Account commands run and exit; they need nothing but the database.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        let pool = PgPoolOptions::new().connect(&database_url).await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        return users::command(&pool, &args).await;
    }

    let mut admin_token = std::env::var("ADMIN_TOKEN").unwrap_or_default();
    if !auth::usable_admin_token(&admin_token) {
        tracing::warn!("ADMIN_TOKEN is unset, a placeholder or shorter than 16 characters - probe registration and removal are disabled");
        admin_token.clear();
    }
    let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());

    let allowed_origin = origin::parse_origin(
        &std::env::var("DASHBOARD_ORIGIN").unwrap_or_default(),
    )?;
    let trusted_proxies = std::env::var("TRUSTED_PROXIES")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::parse)
        .collect::<Result<Vec<std::net::IpAddr>, _>>()?;

    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&database_url)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;
    info!("migrations applied");

    let env = |k: &str| std::env::var(k).ok();
    let mailer = alerts::mailer(env)?;
    let webhook = alerts::webhook(env)?;
    let heartbeat = heartbeat::url(env("HEARTBEAT_URL"))?;
    let settings = match db::load_alert_settings(&pool).await? {
        Some(saved) => saved,
        None => alerts::default_settings(env)?,
    };

    let mut state = AppState::new(
        pool,
        admin_token,
        allowed_origin.clone(),
        trusted_proxies,
    );
    state.mail_configured = mailer.is_some();
    state.webhook_configured = webhook.is_some();
    state.channels = (mailer.clone(), webhook.clone());
    if let Some(zone) = env("TIMEZONE").filter(|z| !z.trim().is_empty()) {
        state.timezone = zone
            .trim()
            .parse()
            .map_err(|_| anyhow::anyhow!("TIMEZONE is not a zone name like Europe/Stockholm"))?;
    }
    *state.alert_settings.write().unwrap() = settings;
    state.alarms.write().unwrap().restore(db::open_alarms(&state.pool).await?);
    let state = Arc::new(state);
    if users::list(&state.pool).await?.is_empty() {
        tracing::warn!("no dashboard account yet - create one with: shawk-server adduser <name>");
    }

    tokio::spawn(offline_sweep::run(state.clone()));
    tokio::spawn(rollup::run(state.clone()));
    tokio::spawn(checks::run(state.clone()));
    if let Some(url) = heartbeat {
        tokio::spawn(heartbeat::run(state.clone(), url));
    }
    if mailer.is_none() {
        info!("ALERT_MAILER_URL is unset - mail alarms are off");
    }
    // Runs without channels too: the history is recorded either way.
    tokio::spawn(alerts::run(state.clone(), mailer, webhook));

    // Routes with their own auth (probe bearer tokens, or the admin
    // shared secret) - never gated by the dashboard session cookie.
    let public = Router::new()
        .route("/api/ingest", routes::ingest::route())
        .route("/api/probes", post(routes::probes::register))
        .route("/api/probes/:id", delete(routes::probes::remove))
        .route("/api/auth/login", post(routes::auth::login))
        .route("/api/auth/logout", post(routes::auth::logout))
        .route("/api/auth/me", get(routes::auth::me))
        .route("/api/ping/:token", get(routes::checks::ping).post(routes::checks::ping))
        .route("/healthz", get(|| async { "ok" }));

    // Routes a logged-in dashboard user can reach.
    let protected = Router::new()
        .route("/api/alerts", routes::alerts::route())
        .route("/api/alerts/history", get(routes::alerts::history))
        .route("/api/alerts/test", post(routes::alerts::test))
        .route("/api/alerts/active", get(routes::alerts::active))
        .route("/api/alerts/ack", post(routes::alerts::ack))
        .route("/api/probes", get(routes::probes::list))
        .route("/api/dashboard/probes", post(routes::probes::register_from_dashboard))
        .route(
            "/api/dashboard/probes/:id",
            delete(routes::probes::remove_from_dashboard).patch(routes::probes::rename),
        )
        .route("/api/dashboard/probes/:id/silence", put(routes::probes::silence))
        .route("/api/probes/:id/history", get(routes::probes::history))
        .route("/api/probes/:id/trend", get(routes::probes::trend))
        .route("/api/checks", get(routes::checks::list).post(routes::checks::create))
        .route("/api/checks/:id", delete(routes::checks::remove))
        .route("/api/ws", get(routes::ws::ws_handler))
        .route_layer(from_fn_with_state(state.clone(), middleware::require_session));

    let app = Router::new()
        .merge(public)
        .merge(protected)
        .layer(
            CorsLayer::new()
                .allow_origin(AllowOrigin::exact(allowed_origin))
                .allow_credentials(true)
                .allow_methods([Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::DELETE, Method::OPTIONS])
                .allow_headers([axum::http::header::CONTENT_TYPE, axum::http::header::AUTHORIZATION]),
        )
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    info!(addr = %bind_addr, "shawk-server listening");
    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await?;

    Ok(())
}
