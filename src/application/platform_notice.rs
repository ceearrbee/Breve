use crate::domain::platform_limits::{self, Host, Limit};
use adw::prelude::*;
use gettextrs::gettext;

fn host() -> Host {
    static HOST: std::sync::OnceLock<Host> = std::sync::OnceLock::new();
    *HOST.get_or_init(|| Host {
        wsl: crate::support::wsl::is_wsl(),
        package: crate::shell::keyring_setup::running_package(),
        web_sandbox: ["bwrap", "xdg-dbus-proxy"]
            .iter()
            .all(|program| glib::find_program_in_path(program).is_some()),
        dictionary: has_dictionary(std::path::Path::new("/usr/share/hunspell")),
        keyring_ready: true,
    })
}

fn host_now() -> Host {
    Host {
        keyring_ready: crate::shell::keyring_setup::last_ready(),
        ..host()
    }
}

fn has_dictionary(dir: &std::path::Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|ext| ext == "dic"))
    })
}

pub(crate) fn limits_here() -> Vec<Limit> {
    platform_limits::limits(host_now())
}

/// Probes the keyring first so the dialog can report its state.
pub(super) fn notice_once(window: &impl IsA<gtk::Widget>) {
    if platform_limits::place(host()).is_none() {
        return;
    }
    let window = window.as_ref().clone();
    glib::spawn_future_local(async move {
        crate::shell::keyring_setup::probe().await;
        let limits = limits_here();
        if platform_limits::has_unseen(&limits, &crate::settings::PLATFORM_NOTICE_SEEN.get()) {
            present(&window);
        }
    });
}

pub(crate) fn present(widget: &impl IsA<gtk::Widget>) {
    let limits = limits_here();
    let Some(place) = platform_limits::place(host_now()) else {
        return;
    };
    if limits.is_empty() {
        return;
    }
    let dialog = crate::support::widgets::alert(
        Some(&platform_limits::heading(place)),
        Some(&platform_limits::body(&limits)),
        &[
            ("close", &gettext("Close")),
            ("help", &gettext("Read More")),
        ],
    );
    if platform_limits::offers_keyring_setup(&limits) {
        dialog.add_response("keyring", &gettext("Keyring Steps"));
        dialog.set_response_appearance("keyring", adw::ResponseAppearance::Suggested);
    }
    dialog.set_default_response(Some("close"));
    let parent = widget.as_ref().root().and_downcast::<gtk::Window>();
    dialog.connect_response(Some("help"), move |_, _| {
        crate::manual::present(parent.as_ref(), Some(platform_limits::help_target(place)));
    });
    let target = widget.as_ref().clone();
    dialog.connect_response(Some("keyring"), move |_, _| {
        crate::shell::keyring_setup::present(&target);
    });
    let seen = crate::settings::PLATFORM_NOTICE_SEEN.get();
    crate::settings::PLATFORM_NOTICE_SEEN.set(&platform_limits::record_after(&limits, &seen));
    dialog.present(Some(widget.as_ref()));
}

#[cfg(test)]
mod tests {
    use super::has_dictionary;

    #[test]
    fn dic_folder_has_dictionary() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert!(!has_dictionary(dir.path()));
        std::fs::write(dir.path().join("en_US.aff"), "").expect("write");
        assert!(!has_dictionary(dir.path()));
        std::fs::write(dir.path().join("en_US.dic"), "").expect("write");
        assert!(has_dictionary(dir.path()));
        assert!(!has_dictionary(&dir.path().join("absent")));
    }
}
