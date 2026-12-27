use crate::{origin::origin_allowed, session::SESSION_COOKIE, state::AppState};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use axum_extra::extract::CookieJar;
use std::sync::Arc;

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    jar: CookieJar,
) -> impl IntoResponse {
    // CORS does not apply to websockets, so check the origin here.
    if !origin_allowed(&headers, &state.allowed_origin) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let token = jar
        .get(SESSION_COOKIE)
        .map(|c| c.value().to_string())
        .unwrap_or_default();
    ws.on_upgrade(move |socket| handle_socket(socket, state, token))
        .into_response()
}

async fn handle_socket(mut socket: WebSocket, state: Arc<AppState>, token: String) {
    let mut rx = state.events.subscribe();
    // A removed account or a new password must also end an open socket.
    let every = std::time::Duration::from_secs(30);
    let mut recheck = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    loop {
        tokio::select! {
            _ = recheck.tick() => {
                if state.session_user(&token).await.is_none() {
                    break;
                }
            }
            event = rx.recv() => {
                match event {
                    Ok(ev) => {
                        // Logout or expiry must also end an already open socket.
                        if state.sessions.get(&token).is_none() {
                            break;
                        }
                        let Ok(text) = serde_json::to_string(&ev) else { continue };
                        if socket.send(Message::Text(text)).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;
    use std::time::Duration;
    use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message as ClientMessage};

    #[tokio::test]
    async fn socket_closes_once_the_session_is_revoked() {
        let pool = sqlx::PgPool::connect_lazy("postgres://x:x@localhost/x").unwrap();
        let origin = "http://localhost:3030";
        let state = Arc::new(AppState::new(
            pool, String::new(), origin.parse().unwrap(), vec![],
        ));
        let token = state.sessions.create("a", "x");
        let app = axum::Router::new()
            .route("/ws", axum::routing::get(ws_handler))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let mut req = format!("ws://{addr}/ws").into_client_request().unwrap();
        req.headers_mut().insert("origin", origin.parse().unwrap());
        req.headers_mut()
            .insert("cookie", format!("{SESSION_COOKIE}={token}").parse().unwrap());
        let (mut client, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;

        state.sessions.revoke(&token);
        let _ = state.events.send(shawk_common::WsEvent::StatusChanged {
            probe_id: uuid::Uuid::nil(),
            status: shawk_common::ProbeStatus::Offline,
        });
        let next = tokio::time::timeout(Duration::from_secs(2), client.next()).await.unwrap();
        assert!(
            !matches!(next, Some(Ok(ClientMessage::Text(_)))),
            "revoked session still received data"
        );
    }
}
