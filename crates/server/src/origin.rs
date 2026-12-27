use axum::http::{header::ORIGIN, HeaderMap, HeaderValue};

/// Parses DASHBOARD_ORIGIN into the exact form browsers send in `Origin`.
pub fn parse_origin(raw: &str) -> anyhow::Result<HeaderValue> {
    let origin = raw.trim().trim_end_matches('/').to_ascii_lowercase();
    let host = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"));
    match host {
        Some(h) if !h.is_empty() && !h.contains(['/', '*']) => Ok(origin.parse()?),
        _ => anyhow::bail!("DASHBOARD_ORIGIN must look like https://host[:port], got {raw:?}"),
    }
}

pub fn origin_allowed(headers: &HeaderMap, allowed: &HeaderValue) -> bool {
    headers.get(ORIGIN) == Some(allowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_slash_is_stripped() {
        assert_eq!(parse_origin("https://a.example/").unwrap(), "https://a.example");
    }

    #[test]
    fn rejects_empty_wildcard_and_paths() {
        assert!(parse_origin("").is_err());
        assert!(parse_origin("*").is_err());
        assert!(parse_origin("https://a.example/app").is_err());
    }

    #[test]
    fn only_exact_origin_is_allowed() {
        let ok = parse_origin("https://a.example").unwrap();
        let mut h = HeaderMap::new();
        assert!(!origin_allowed(&h, &ok));
        h.insert("origin", "https://b.a.example".parse().unwrap());
        assert!(!origin_allowed(&h, &ok));
        h.insert("origin", ok.clone());
        assert!(origin_allowed(&h, &ok));
    }
}
