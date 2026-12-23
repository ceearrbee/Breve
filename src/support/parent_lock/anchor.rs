use std::path::PathBuf;

use super::record::Parent;

const FILE: &str = "/etc/breve/parental.json";

// A Flatpak sees the host's /etc under /run/host with `--filesystem=host-etc:ro`.
pub(crate) fn path() -> PathBuf {
    if std::path::Path::new("/.flatpak-info").exists() {
        PathBuf::from("/run/host").join(FILE.trim_start_matches('/'))
    } else {
        PathBuf::from(FILE)
    }
}

/// A file that can't be read counts as present, so every limit stays on.
pub(crate) fn read() -> Option<Parent> {
    after_read(std::fs::read(path()))
}

fn after_read(read: std::io::Result<Vec<u8>>) -> Option<Parent> {
    match read {
        Ok(bytes) => Some(Parent::parse(&bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            tracing::warn!(%error, "the parental controls anchor can't be read; every limit is on");
            Some(Parent::default())
        }
    }
}

// Without the `chmod`, a strict umask makes a file Breve can't read, and every limit locks.
pub(crate) fn install_command(parent: &Parent) -> String {
    format!(
        "sudo mkdir -p /etc/breve && echo '{}' | sudo tee {FILE} >/dev/null \
         && sudo chmod 755 /etc/breve && sudo chmod 644 {FILE}",
        parent.to_json()
    )
}

pub(crate) fn remove_command() -> String {
    format!("sudo rm {FILE}")
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotDone {
    Dismissed,
    Failed(String),
}

impl From<String> for NotDone {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

// pkexec ends with 126 when its prompt is dismissed.
fn outcome(code: Option<i32>) -> Result<(), NotDone> {
    match code {
        Some(0) => Ok(()),
        Some(126) => Err(NotDone::Dismissed),
        _ => Err(NotDone::Failed(format!("pkexec ended with {code:?}"))),
    }
}

pub(crate) async fn install(parent: &Parent) -> Result<(), NotDone> {
    let json = parent.to_json();
    run_pkexec(&["install", "-Dm644", "/dev/stdin", FILE], Some(json)).await
}

pub(crate) async fn remove() -> Result<(), NotDone> {
    run_pkexec(&["rm", "-f", FILE], None).await
}

async fn run_pkexec(args: &[&str], input: Option<String>) -> Result<(), NotDone> {
    use std::io::Write as _;
    if std::path::Path::new("/.flatpak-info").exists() {
        return Err("pkexec isn't available in a Flatpak".to_owned().into());
    }
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    crate::support::runtime::spawn_blocking_tokio(move || {
        let mut child = std::process::Command::new("pkexec")
            .args(&args)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|error| error.to_string())?;
        // Dropping stdin sends end of file. A dismissed prompt can close the pipe first, so read
        // the exit status before a write error counts.
        let sent = match (child.stdin.take(), input) {
            (Some(mut stdin), Some(input)) => stdin.write_all(input.as_bytes()),
            _ => Ok(()),
        };
        let status = child.wait().map_err(|error| error.to_string())?;
        outcome(status.code())?;
        sent.map_err(|error| error.to_string().into())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_anchor_is_absent() {
        let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert_eq!(after_read(Err(missing)), None);
    }

    #[test]
    fn dismissed_prompt_is_no_failure() {
        assert_eq!(outcome(Some(0)), Ok(()));
        assert_eq!(outcome(Some(126)), Err(NotDone::Dismissed));
        for code in [Some(1), Some(127), None] {
            assert!(matches!(outcome(code), Err(NotDone::Failed(_))));
        }
    }

    #[test]
    fn unreadable_anchor_locks() {
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let anchor = after_read(Err(denied)).expect("counts as present");
        assert!(anchor.unlock("").is_none());
    }

    #[test]
    fn install_command_quotes_json() {
        let command = install_command(&Parent::default());
        assert!(command.contains("'{\"salt\":\"\",\"rounds\":0,\"key\":\"\"}'"));
        assert!(
            command.contains("/etc/breve/parental.json >/dev/null && sudo chmod 755 /etc/breve")
        );
        assert!(command.ends_with("sudo chmod 644 /etc/breve/parental.json"));
    }
}
