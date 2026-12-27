use axum::http::{header::ORIGIN, HeaderMap, HeaderValue};

/// Parses DASHBOARD_ORIGIN into the exact form browsers send in `Origin`.
pub fn parse_origin(raw: &str) -> anyhow::Result<HeaderValue> {
    let origin = raw.trim().trim_end_matches('/').to_ascii_lowercase();
    // Browsers leave the default port out of `Origin`.
    let default_port = if origin.starts_with("https://") { ":443" } else { ":80" };
    let origin = origin.strip_suffix(default_port).unwrap_or(&origin).to_string();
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
    fn default_port_is_stripped() {
        assert_eq!(parse_origin("https://a.example:443").unwrap(), "https://a.example");
        assert_eq!(parse_origin("http://a.example:80/").unwrap(), "http://a.example");
        assert_eq!(parse_origin("https://a.example:80").unwrap(), "https://a.example:80");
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
