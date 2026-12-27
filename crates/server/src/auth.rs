use rand::RngCore;
use sha2::{Digest, Sha256};

const MIN_ADMIN_TOKEN_LEN: usize = 16;

/// Guessable tokens (short, or the .env.example placeholder) are refused.
pub fn usable_admin_token(token: &str) -> bool {
    token.len() >= MIN_ADMIN_TOKEN_LEN && token != "change-me"
}

/// Compares hashes without early exit, so timing reveals nothing about the token.
pub fn admin_token_matches(provided: &str, expected: &str) -> bool {
    let diff = hash_token(provided)
        .bytes()
        .zip(hash_token(expected).bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b));
    !expected.is_empty() && diff == 0
}

/// Generates a new random probe token (shown once) and its stored hash.
pub fn generate_token() -> (String, String) {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let token = format!("shawk_{}", hex::encode(bytes));
    let hash = hash_token(&token);
    (token, hash)
}

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_admin_tokens_are_rejected() {
        assert!(!usable_admin_token(""));
        assert!(!usable_admin_token("change-me"));
        assert!(!usable_admin_token("short-secret"));
        assert!(usable_admin_token(&"a1".repeat(32)));
    }

    #[test]
    fn admin_token_must_match_exactly() {
        let t = "a1".repeat(32);
        assert!(admin_token_matches(&t, &t));
        assert!(!admin_token_matches("a1", &t));
        assert!(!admin_token_matches("", ""));
    }
}
