use super::key_files::{passphrase_ok, Passphrase};
use super::*;

#[test]
fn checking_page_asks_again() {
    skip_without_gtk!();
    let page = SecurityPage::default();
    let checking = EncryptionStatus {
        session_verified: true,
        recovery: crate::matrix::RecoveryStatus::Disabled,
        backup: crate::matrix::BackupBlock::Unknown,
    };
    page.populate(checking);
    assert_eq!(page.imp().affordance.get(), RecoveryAffordance::Checking);
    assert!(page.imp().recheck_due.get());
    assert!(!page.imp().setup_group.get_visible());
    assert!(!page.imp().reset_group.get_visible());
    let settled = EncryptionStatus {
        backup: crate::matrix::BackupBlock::Clear,
        ..checking
    };
    page.imp().recheck_due.set(false);
    page.populate(settled);
    assert!(!page.imp().recheck_due.get(), "no recheck due");
}

// The new key's dialog stays until the key is copied or "Saved It" is pressed.
#[test]
fn key_dialog_holds_until_saved() {
    skip_without_gtk!();
    let (dialog, copy) = key_dialog("EsTc 1234");
    assert!(!dialog.can_close());
    assert!(dialog.has_response("saved"));
    copy.emit_clicked();
    assert!(dialog.can_close());
}

// "Saved It" closes the dialog even before a copy.
#[test]
fn ended_session_keeps_unsaved_key() {
    use adw::prelude::*;
    skip_without_gtk!();
    let host = adw::Window::new();
    host.present();
    let (dialog, copy) = super::key_dialog("EsTj 1234");
    dialog.present(Some(&host));
    crate::support::one_window::close_with_dialogs(&host);
    assert!(host.is_visible() && host.visible_dialog().is_some());
    copy.emit_clicked();
    crate::support::one_window::close_with_dialogs(&host);
    assert!(!host.is_visible());
}

#[test]
fn saved_it_closes_key_dialog() {
    skip_without_gtk!();
    let (dialog, _) = key_dialog("EsTc 1234");
    let window = gtk::Window::new();
    window.present();
    dialog.present(Some(&window));
    crate::test_support::pump();
    let saved = button_labelled(dialog.upcast_ref(), "Saved It").expect("the Saved It button");
    saved.emit_clicked();
    // force_close() takes the dialog off its window without a `closed` signal.
    assert!(crate::test_support::pump_until(|| dialog
        .parent()
        .is_none()));
    window.close();
}

#[test]
fn key_dialog_saves_to_file() {
    skip_without_gtk!();
    let (dialog, _) = key_dialog("EsTc 1234");
    let extra = dialog.extra_child().expect("the key and its buttons");
    assert!(button_labelled(&extra, "Save to File…").is_some());
}

#[cfg(unix)]
#[gtk::test]
async fn key_file_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("a folder");
    let path = dir.path().join("key.txt");
    let chosen = crate::support::files::Chosen::Local(dir.path().join("key.txt"));
    key_files::write_key(&chosen, "EsTc 1234".to_owned())
        .await
        .expect("saved");
    assert_eq!(std::fs::read_to_string(&path).expect("read"), "EsTc 1234\n");
    let mode = std::fs::metadata(&path).expect("mode").permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let gone = crate::support::files::Chosen::Local(dir.path().join("none/key.txt"));
    assert!(key_files::write_key(&gone, "k".to_owned()).await.is_err());
}

fn button_labelled(widget: &gtk::Widget, label: &str) -> Option<gtk::Button> {
    if let Some(button) = widget.downcast_ref::<gtk::Button>() {
        if button.label().as_deref() == Some(label) {
            return Some(button.clone());
        }
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(found) = button_labelled(&current, label) {
            return Some(found);
        }
        child = current.next_sibling();
    }
    None
}

// Escape and Ctrl+W call close(), which waits for the copy.
#[test]
fn key_dialog_close_waits_for_copy() {
    skip_without_gtk!();
    let (dialog, copy) = key_dialog("EsTc 1234");
    let window = gtk::Window::new();
    window.present();
    dialog.present(Some(&window));
    crate::test_support::pump();
    let closed = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = closed.clone();
    dialog.connect_closed(move |_| seen.set(true));
    dialog.close();
    crate::test_support::pump();
    assert!(!closed.get(), "closed before the copy");
    copy.emit_clicked();
    dialog.close();
    assert!(crate::test_support::pump_until(|| closed.get()));
    window.close();
}

#[test]
fn closed_page_key_opens_dialog() {
    assert!(key_needs_dialog(false));
    assert!(!key_needs_dialog(true));
}

#[test]
fn passphrase_needs_length_and_match() {
    assert!(!passphrase_ok(Passphrase::New, "", ""));
    assert!(!passphrase_ok(Passphrase::New, "short", "short"));
    assert!(!passphrase_ok(
        Passphrase::New,
        "long enough",
        "long enougj"
    ));
    assert!(passphrase_ok(Passphrase::New, "long enough", "long enough"));
    assert!(!passphrase_ok(Passphrase::Existing, "", ""));
    assert!(passphrase_ok(Passphrase::Existing, "x", ""));
}

// The SDK refuses a first set-up over a backup this device can't open.
#[test]
fn unopenable_backup_offers_replace() {
    let create = setup_copy(RecoveryAffordance::Create);
    let reset = setup_copy(RecoveryAffordance::Reset);
    assert_ne!(create, reset);
    assert!(reset.button.contains("Replace"));
    assert!(reset.title.contains("Replace"));
}

#[test]
fn security_page_builds_its_template() {
    skip_without_gtk!();
    let window = SecurityPage::default();
    assert_eq!(window.imp().session_row.title(), "Verification");
    window.restore();
    assert!(window.imp().client.borrow().is_none());
}

#[test]
fn restore_waits_for_key() {
    skip_without_gtk!();
    let page = SecurityPage::default();
    let imp = page.imp();
    assert!(!imp.restore_group.is_visible(), "hidden while it checks");
    assert!(!imp.restore_button.is_sensitive());
    imp.recovery_key_row.set_text("EsTb abcd");
    assert!(imp.restore_button.is_sensitive());
    imp.recovery_key_row.set_text("   ");
    assert!(!imp.restore_button.is_sensitive());
}

#[test]
fn reset_click_waits_for_answer() {
    skip_without_gtk!();
    let page = SecurityPage::default();
    page.imp()
        .client
        .replace(Some(crate::test_support::offline_client()));
    page.imp().reset_identity_button.emit_clicked();
    assert!(!page.imp().reset_identity_button.is_sensitive());
}
