use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use std::{collections::HashMap, sync::RwLock};

pub const SESSION_COOKIE: &str = "shawk_session";
const SESSION_TTL_HOURS: i64 = 12;

#[derive(Clone)]
pub struct Session {
    pub username: String,
    /// The password hash at login: a new password or a removed account ends the session.
    pub stamp: String,
    pub expires_at: DateTime<Utc>,
}

/// Simple in-memory session store. A server restart logs everyone out,
/// which is an acceptable tradeoff for a small self-hosted dashboard.
#[derive(Default)]
pub struct SessionStore {
    sessions: RwLock<HashMap<String, Session>>,
}

impl SessionStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn create(&self, username: &str, stamp: &str) -> String {
        let mut bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut bytes);
        let token = hex::encode(bytes);
        let session = Session {
            username: username.to_string(),
            stamp: stamp.to_string(),
            expires_at: Utc::now() + Duration::hours(SESSION_TTL_HOURS),
        };
        let mut sessions = self.sessions.write().unwrap();
        sessions.retain(|_, s| s.expires_at >= Utc::now());
        sessions.insert(token.clone(), session);
        token
    }

    /// Returns the session if the token is known and unexpired. Use
    /// `AppState::session_user`, which also checks that the account still stands.
    pub fn get(&self, token: &str) -> Option<Session> {
        let sessions = self.sessions.read().unwrap();
        let session = sessions.get(token)?;
        if session.expires_at < Utc::now() {
            None
        } else {
            Some(session.clone())
        }
    }

    pub fn revoke(&self, token: &str) {
        self.sessions.write().unwrap().remove(token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_sessions_are_dropped_on_create() {
        let store = SessionStore::new();
        let old = store.create("a", "x");
        store.sessions.write().unwrap().get_mut(&old).unwrap().expires_at =
            Utc::now() - Duration::hours(1);
        store.create("b", "y");
        assert_eq!(store.sessions.read().unwrap().len(), 1);
    }
}
