use gettextrs::gettext;

use super::*;

pub(super) fn crash_copy(log: Option<&std::path::Path>) -> (String, String) {
    let heading = gettext("Breve stopped because of an error");
    let mut body = gettext(
        "To report the problem, copy the diagnostics and send them with a description of what you did. They contain no message content.",
    );
    if let Some(log) = log {
        body.push_str("\n\n");
        body.push_str(&log.display().to_string());
    }
    (heading, body)
}

pub(super) fn notice_crash(window: &MatrixClientWindow) -> bool {
    if !crate::logging::crash::take() {
        return false;
    }
    let log = crate::logging::previous_log_file_path();
    let (heading, body) = crash_copy(log.as_deref());
    let dialog = crate::support::widgets::alert(
        Some(&heading),
        Some(&body),
        &[
            ("close", &gettext("Close")),
            ("copy", &gettext("Copy Diagnostics")),
        ],
    );
    dialog.set_response_appearance("copy", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("copy"));
    dialog.connect_response(
        Some("copy"),
        weak!(window, move |_, _| copy_diagnostics(&window, log.clone())),
    );
    dialog.present(Some(window));
    true
}

fn copy_diagnostics(window: &MatrixClientWindow, log: Option<std::path::PathBuf>) {
    let memory = crate::support::metrics::diagnostics_line();
    let text = crate::support::runtime::spawn_blocking_tokio(move || {
        crate::logging::diagnostics::report(&memory, log.as_deref())
    });
    crate::support::widgets::when_ready(window, text, |window, text| {
        let Ok(text) = text else {
            return;
        };
        window.clipboard().set_text(&text);
        window.toast(&gettext("Diagnostics copied to clipboard"));
    });
}

#[cfg(test)]
mod tests {
    use super::crash_copy;

    #[test]
    fn dialog_shows_log_path() {
        let path = std::path::Path::new("/home/u/.cache/breve/logs/breve.1.log");
        let (heading, body) = crash_copy(Some(path));
        assert!(heading.contains("error"));
        assert!(body.contains("breve.1.log"));
        assert!(body.contains("no message content"));
        let (_, alone) = crash_copy(None);
        assert!(!alone.contains('/'));
    }
}
