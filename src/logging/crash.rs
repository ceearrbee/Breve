//! The mark holds the time and source location, never the panic message.

use std::path::Path;
use std::sync::Mutex;

const MARK: &str = "crashed";

// The lock orders a mark against the removal, so a write can't land after a clean shutdown.
static ENDED: Mutex<bool> = Mutex::new(false);

pub(crate) fn mark(location: &str) {
    if let Some(dir) = super::log_dir() {
        mark_in(&dir, location, &ENDED);
    }
}

pub(crate) fn clear() {
    // Called before taking the lock: a panic in `log_dir` runs the hook, which takes the lock.
    let dir = super::log_dir();
    let mut ended = crate::support::locks::lock(&ENDED);
    *ended = true;
    let removed = dir.map(|dir| remove_mark(&dir));
    // The lock drops before logging: a panic in the log runs the hook, which takes the lock.
    drop(ended);
    if let Some(Err(error)) = removed {
        tracing::warn!(kind = ?error.kind(), "failed to remove crash mark");
    }
}

pub(crate) fn take() -> bool {
    super::log_dir().is_some_and(|dir| take_from(&dir))
}

fn mark_in(dir: &Path, location: &str, ended: &Mutex<bool>) {
    let ended = crate::support::locks::lock(ended);
    if *ended {
        return;
    }
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let text = format!("{seconds} {location}\n");
    let _ = crate::support::paths::write_private(&dir.join(MARK), text.as_bytes());
}

fn clear_in(dir: &Path) {
    if let Err(error) = remove_mark(dir) {
        tracing::warn!(kind = ?error.kind(), "failed to remove crash mark");
    }
}

fn remove_mark(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(dir.join(MARK)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn take_from(dir: &Path) -> bool {
    let path = dir.join(MARK);
    let present = path.exists();
    clear_in(dir);
    present
}

#[cfg(test)]
mod tests {
    use super::{clear_in, take_from, Mutex, MARK};

    fn mark_in(dir: &std::path::Path, location: &str) {
        super::mark_in(dir, location, &Mutex::new(false));
    }

    #[test]
    fn panic_after_shutdown_no_mark() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ended = Mutex::new(true);
        super::mark_in(dir.path(), "src/lib.rs:1:1", &ended);
        assert!(!take_from(dir.path()));
    }

    #[test]
    fn failed_removal_reported() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(super::remove_mark(dir.path()).is_ok());
        std::fs::create_dir(dir.path().join(MARK)).expect("dir");
        assert!(super::remove_mark(dir.path()).is_err());
    }

    #[test]
    fn mark_is_taken_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(!take_from(dir.path()));
        mark_in(dir.path(), "src/chat/mod.rs:42:9");
        assert!(take_from(dir.path()));
        assert!(!take_from(dir.path()), "the notice shows once");
    }

    #[test]
    fn clean_shutdown_removes_mark() {
        let dir = tempfile::tempdir().expect("tempdir");
        mark_in(dir.path(), "src/lib.rs:1:1");
        clear_in(dir.path());
        assert!(!take_from(dir.path()));
    }

    #[test]
    fn non_utf8_mark_counts_as_crash() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(MARK), [0xff, 0xfe, 0x00]).expect("write");
        assert!(take_from(dir.path()));
        assert!(!dir.path().join(MARK).exists());
    }

    #[test]
    fn mark_holds_time_and_location() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().expect("tempdir");
        mark_in(dir.path(), "src/chat/mod.rs:42:9");
        let path = dir.path().join(MARK);
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(text.trim_end().ends_with(" src/chat/mod.rs:42:9"), "{text}");
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
}
