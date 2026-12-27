//! What systemd and Docker say is running.

use shawk_common::ServiceInfo;
use std::time::Duration;
use tokio::process::Command;

const MAX_PER_KIND: usize = 500;

/// A kind that cannot be listed (not installed, no permission) is left out.
pub async fn list() -> Vec<ServiceInfo> {
    let mut out = Vec::new();
    let systemd = [
        "list-units", "--type=service", "--state=active,failed", "--plain", "--no-legend", "--no-pager",
    ];
    if let Some(text) = run("systemctl", &systemd).await {
        add(&mut out, "service:", parse_systemd(&text));
    }
    if let Some(text) = run("docker", &["ps", "-a", "--format", "{{.Names}}\t{{.State}}"]).await {
        add(&mut out, "docker:", parse_docker(&text));
    }
    out
}

fn add(out: &mut Vec<ServiceInfo>, prefix: &str, found: Vec<(&str, bool, &str)>) {
    out.push(ServiceInfo { name: prefix.into(), up: true, state: "listed".into() });
    out.extend(found.into_iter().take(MAX_PER_KIND).map(|(name, up, state)| ServiceInfo {
        name: format!("{prefix}{name}"),
        up,
        state: state.into(),
    }));
}

async fn run(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).kill_on_drop(true).output();
    let output = tokio::time::timeout(Duration::from_secs(5), output).await.ok()?.ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `nginx.service loaded active running A web server`
fn parse_systemd(text: &str) -> Vec<(&str, bool, &str)> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let unit = fields.next()?.strip_suffix(".service")?;
            let active = fields.nth(1)?;
            Some((unit, active == "active", active))
        })
        .collect()
}

fn parse_docker(text: &str) -> Vec<(&str, bool, &str)> {
    text.lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, state)| (name, state == "running", state))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_units_and_containers() {
        let units = "nginx.service loaded active running A web server\n\
                     backup.service loaded failed failed Nightly backup\n";
        assert_eq!(parse_systemd(units), [("nginx", true, "active"), ("backup", false, "failed")]);
        assert_eq!(
            parse_docker("web\trunning\ndb\texited\n"),
            [("web", true, "running"), ("db", false, "exited")]
        );
    }
}
