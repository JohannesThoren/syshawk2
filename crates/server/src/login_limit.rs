use axum::http::HeaderMap;
use std::{
    collections::{HashMap, VecDeque},
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

const MAX_ATTEMPTS: usize = 5;
const WINDOW: Duration = Duration::from_secs(15 * 60);

/// In-memory count of recent login attempts per username and per client IP.
#[derive(Default)]
pub struct LoginLimiter {
    attempts: Mutex<HashMap<String, VecDeque<Instant>>>,
}

fn keys(user: &str, ip: IpAddr) -> [String; 2] {
    [format!("user:{user}"), format!("ip:{ip}")]
}

impl LoginLimiter {
    /// Counts the attempt up front, so parallel requests cannot slip past.
    pub fn try_acquire(&self, user: &str, ip: IpAddr, now: Instant) -> bool {
        let mut map = self.attempts.lock().unwrap();
        map.retain(|_, times| {
            while times.front().is_some_and(|t| now.saturating_duration_since(*t) > WINDOW) {
                times.pop_front();
            }
            !times.is_empty()
        });
        let keys = keys(user, ip);
        if keys.iter().any(|k| map.get(k).is_some_and(|t| t.len() >= MAX_ATTEMPTS)) {
            return false;
        }
        for key in keys {
            map.entry(key).or_default().push_back(now);
        }
        true
    }

    pub fn succeeded(&self, user: &str, ip: IpAddr) {
        let [user_key, ip_key] = keys(user, ip);
        let mut map = self.attempts.lock().unwrap();
        map.remove(&user_key);
        if let Some(times) = map.get_mut(&ip_key) {
            times.pop_back();
        }
    }
}

/// `X-Real-IP` is only believed when the connection comes from a trusted proxy.
pub fn client_ip(peer: IpAddr, headers: &HeaderMap, trusted: &[IpAddr]) -> IpAddr {
    if !trusted.contains(&peer) {
        return peer;
    }
    headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(peer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    const IP: IpAddr = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
    const OTHER: IpAddr = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));

    #[test]
    fn sixth_attempt_is_blocked_until_window_passes() {
        let (l, t) = (LoginLimiter::default(), Instant::now());
        for _ in 0..5 {
            assert!(l.try_acquire("a", IP, t));
        }
        assert!(!l.try_acquire("a", IP, t));
        assert!(!l.try_acquire("a", OTHER, t), "per user");
        assert!(!l.try_acquire("b", IP, t), "per ip");
        assert!(l.try_acquire("a", IP, t + Duration::from_secs(901)));
    }

    #[test]
    fn success_does_not_count() {
        let (l, t) = (LoginLimiter::default(), Instant::now());
        for _ in 0..20 {
            assert!(l.try_acquire("a", IP, t));
            l.succeeded("a", IP);
        }
    }

    #[test]
    fn concurrent_attempts_cannot_exceed_limit() {
        let (l, t) = (LoginLimiter::default(), Instant::now());
        let allowed = std::thread::scope(|s| {
            let handles: Vec<_> = (0..50).map(|_| s.spawn(|| l.try_acquire("a", IP, t))).collect();
            handles.into_iter().map(|h| h.join().unwrap()).filter(|ok| *ok).count()
        });
        assert_eq!(allowed, 5);
    }

    #[test]
    fn x_real_ip_only_from_trusted_proxy() {
        let mut h = HeaderMap::new();
        h.insert("x-real-ip", "203.0.113.9".parse().unwrap());
        assert_eq!(client_ip(IP, &h, &[]), IP);
        assert_eq!(client_ip(IP, &h, &[IP]), "203.0.113.9".parse::<IpAddr>().unwrap());
    }
}
