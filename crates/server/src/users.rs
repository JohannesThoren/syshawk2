//! The dashboard's own accounts.

use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use sqlx::PgPool;
use std::sync::OnceLock;

pub const MIN_PASSWORD_LEN: usize = 10;

pub fn valid_username(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c))
}

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("could not hash the password: {e}"))
}

/// `stored` is `None` for an unknown user. That still costs one hash, so the
/// response time does not reveal which names exist.
pub fn verify(password: &str, stored: Option<&str>) -> bool {
    static DUMMY: OnceLock<String> = OnceLock::new();
    let hash = match stored {
        Some(hash) => hash,
        None => DUMMY.get_or_init(|| hash_password("no such user").unwrap_or_default()),
    };
    let ok = PasswordHash::new(hash).is_ok_and(|parsed| {
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    });
    ok && stored.is_some()
}

pub async fn password_hash_of(pool: &PgPool, username: &str) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT password_hash FROM users WHERE username = $1")
        .bind(username)
        .fetch_optional(pool)
        .await
}

/// Creates the account, or gives an existing one a new password.
pub async fn save(pool: &PgPool, username: &str, password_hash: &str) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO users (username, password_hash) VALUES ($1, $2)
         ON CONFLICT (username) DO UPDATE SET password_hash = $2",
    )
    .bind(username)
    .bind(password_hash)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete(pool: &PgPool, username: &str) -> sqlx::Result<bool> {
    let result = sqlx::query("DELETE FROM users WHERE username = $1")
        .bind(username)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn list(pool: &PgPool) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT username FROM users ORDER BY username")
        .fetch_all(pool)
        .await
}

/// Asks twice on a terminal; reads one line when piped.
fn read_password() -> anyhow::Result<String> {
    use std::io::{BufRead, IsTerminal};
    let stdin = std::io::stdin();
    if !stdin.is_terminal() {
        let mut line = String::new();
        stdin.lock().read_line(&mut line)?;
        return Ok(line.trim_end_matches(['\r', '\n']).to_string());
    }
    let first = rpassword::prompt_password("new password: ")?;
    anyhow::ensure!(
        first == rpassword::prompt_password("again: ")?,
        "the passwords differ"
    );
    Ok(first)
}

pub const USAGE: &str = "usage: shawk-server [adduser <name> | deluser <name> | users]";

/// The account commands; they need only the database.
pub async fn command(pool: &PgPool, args: &[String]) -> anyhow::Result<()> {
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["adduser", name] => {
            anyhow::ensure!(
                valid_username(name),
                "a name is 1 to 64 of a-z, 0-9, dot, dash and underscore"
            );
            let password = read_password()?;
            anyhow::ensure!(
                password.chars().count() >= MIN_PASSWORD_LEN,
                "use at least {MIN_PASSWORD_LEN} characters"
            );
            save(pool, name, &hash_password(&password)?).await?;
            println!("saved account {name}");
        }
        ["deluser", name] => {
            anyhow::ensure!(delete(pool, name).await?, "no account called {name}");
            println!("removed account {name}");
        }
        ["users"] => {
            for name in list(pool).await? {
                println!("{name}");
            }
        }
        _ => anyhow::bail!(USAGE),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_password_verifies() {
        let hash = hash_password("correct horse battery").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify("correct horse battery", Some(&hash)));
        assert!(!verify("correct horse batter", Some(&hash)));
        assert!(!verify("no such user", None));
        assert!(!verify("x", Some("not a hash")));
    }

    #[test]
    fn hashes_are_salted() {
        assert_ne!(hash_password("same password").unwrap(), hash_password("same password").unwrap());
    }

    #[test]
    fn usernames_are_restricted() {
        assert!(valid_username("johannes") && valid_username("a.b-c_1"));
        for bad in ["", "Johannes", "a b", "å", &"a".repeat(65)] {
            assert!(!valid_username(bad), "{bad}");
        }
    }
}
