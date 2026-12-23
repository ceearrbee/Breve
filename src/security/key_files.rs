use adw::prelude::*;
use gettextrs::gettext;

use super::SecurityPage;

impl SecurityPage {
    pub(super) fn export_keys(&self) {
        let this = self.clone();
        if crate::support::parent_prompt::guard(self.upcast_ref(), move || {
            this.export_keys();
        }) {
            return;
        }
        self.prompt_passphrase(
            &gettext("Export keys"),
            &gettext("Choose a passphrase of 8 or more characters to encrypt the exported keys."),
            Passphrase::New,
            weak!(self as window, move |passphrase| {
                let parent = window.root().and_downcast::<gtk::Window>();
                crate::support::files::ask_save(
                    parent.as_ref(),
                    &gettext("Export keys"),
                    "breve-keys.txt",
                    glib::clone!(
                        #[weak]
                        window,
                        move |chosen| window.run_export(chosen, passphrase)
                    ),
                );
            }),
        );
    }

    fn run_export(&self, chosen: crate::support::files::Chosen, passphrase: String) {
        let Some(client) = self.client() else {
            return;
        };
        // The SDK needs a real file, so a file with no local path goes through a staging file that
        // `settle` moves.
        let Some(staged) = chosen.staging_path() else {
            self.report(&gettext("Couldn't export the keys"));
            return;
        };
        glib::spawn_future_local(weak!(self as window, async move {
            let written = staged.clone();
            let result = crate::support::runtime::spawn_tokio_try(async move {
                // Set to 0600 before the SDK writes, and its `File::create` keeps the mode. A
                // failure keeps the old export.
                if let Err(error) = crate::support::paths::create_private(&written) {
                    tracing::warn!(%error, "failed to make key export file private");
                }
                let result = crate::matrix::export_keys(&client, written.clone(), passphrase).await;
                if result.is_err() {
                    crate::logging::warn_err(
                        "failed to remove key file staging copy",
                        crate::support::files::remove_if_present(&written),
                    );
                }
                result
            })
            .await
            .map_err(|error| {
                tracing::warn!(%error, "key export failed");
                error.message()
            });
            let outcome = match result {
                Ok(()) => {
                    restrict_to_owner(&staged);
                    chosen.settle(&staged).await
                }
                Err(error) => Err(error),
            };
            match outcome {
                Ok(()) => {
                    window.report(&gettext("Keys exported"));
                }
                Err(error) => window.report(&error),
            }
        }));
    }

    pub(super) fn import_keys(&self) {
        let this = self.clone();
        if crate::support::parent_prompt::guard(self.upcast_ref(), move || {
            this.import_keys();
        }) {
            return;
        }
        let parent = self.root().and_downcast::<gtk::Window>();
        crate::support::files::ask_one(
            parent.as_ref(),
            &gettext("Import keys"),
            &crate::support::files::Kinds::any(),
            weak!(self as window, move |chosen| {
                window.prompt_passphrase(
                    &gettext("Import keys"),
                    &gettext("Enter the passphrase for this key backup."),
                    Passphrase::Existing,
                    glib::clone!(
                        #[weak]
                        window,
                        #[strong]
                        chosen,
                        move |passphrase| window.run_import(chosen.clone(), passphrase)
                    ),
                );
            }),
        );
    }

    fn run_import(&self, chosen: crate::support::files::Chosen, passphrase: String) {
        let Some(client) = self.client() else {
            return;
        };
        glib::spawn_future_local(weak!(self as window, async move {
            // The SDK needs a real file, so copy to the private cache. The copy holds room keys and
            // is removed after the import.
            let path = match chosen.readable_path().await {
                Ok(path) => path,
                Err(why) => {
                    window.report(&why.message());
                    return;
                }
            };
            let copy = (Some(path.as_path()) != chosen.local_path()).then(|| path.clone());
            let result = crate::support::runtime::spawn_tokio_try(async move {
                crate::matrix::import_keys(&client, path, passphrase).await
            })
            .await;
            if let Some(copy) = copy {
                crate::logging::warn_err(
                    "failed to remove key file copy",
                    crate::support::files::remove_if_present(&copy),
                );
            }
            match result {
                Ok(count) => window.report(
                    &gettextrs::ngettext(
                        "{count} key imported",
                        "{count} keys imported",
                        u32::try_from(count).unwrap_or(u32::MAX),
                    )
                    .replace("{count}", &count.to_string()),
                ),
                Err(error) => {
                    tracing::warn!(%error, "key import failed");
                    window.report(&error.message());
                }
            }
        }));
    }

    fn prompt_passphrase(
        &self,
        title: &str,
        body: &str,
        kind: Passphrase,
        on_ok: impl Fn(String) + 'static,
    ) {
        use crate::support::password_dialog as fields_of;
        let entry = fields_of::password_row(&gettext("Passphrase"));
        let again = fields_of::password_row(&gettext("Confirm passphrase"));
        again.set_visible(kind == Passphrase::New);
        let problem = fields_of::problem_label();
        let field = entry.clone();
        let dialog = crate::support::widgets::confirm_dialog(
            title,
            body,
            &gettext("Continue"),
            adw::ResponseAppearance::Suggested,
            move || on_ok(field.text().to_string()),
        );
        let fields = gtk::Box::new(gtk::Orientation::Vertical, 0);
        fields.append(&fields_of::field_list(&[
            entry.upcast_ref(),
            again.upcast_ref(),
        ]));
        fields.append(&problem);
        dialog.set_extra_child(Some(&fields));
        dialog.set_default_response(Some("confirm"));
        let check = glib::clone!(
            #[weak]
            dialog,
            #[weak]
            entry,
            #[weak]
            again,
            #[weak]
            problem,
            move || {
                let ok = passphrase_ok(kind, &entry.text(), &again.text());
                dialog.set_response_enabled("confirm", ok);
                let why = (kind == Passphrase::New)
                    .then(|| {
                        fields_of::PairProblem::of(
                            &entry.text(),
                            &again.text(),
                            MIN_EXPORT_PASSPHRASE,
                        )
                    })
                    .flatten();
                fields_of::show_pair_problem(&problem, &entry, &again, why);
            }
        );
        check();
        let recheck = check.clone();
        entry.connect_changed(move |_| check());
        again.connect_changed(move |_| recheck());
        dialog.present(Some(self));
    }
}

pub(super) fn save_key_from(
    button: &gtk::Button,
    dialog: &adw::AlertDialog,
    note: &gtk::Label,
    shown: &gtk::Label,
) {
    button.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[weak]
        note,
        #[weak]
        shown,
        move |button| {
            let parent = button.root().and_downcast::<gtk::Window>();
            let key = shown.text().to_string();
            crate::support::files::ask_save(
                parent.as_ref(),
                &gettext("Save Recovery Key"),
                "breve-recovery-key.txt",
                move |chosen| {
                    glib::spawn_future_local(async move {
                        note.set_label(&match write_key(&chosen, key).await {
                            Ok(()) => {
                                dialog.set_can_close(true);
                                gettext("Recovery key saved")
                            }
                            Err(error) => {
                                tracing::warn!(%error, "failed to save the recovery key");
                                gettext("Couldn't save the key. Try another folder.")
                            }
                        });
                        note.set_visible(true);
                    });
                },
            );
        }
    ));
}

pub(super) async fn write_key(
    chosen: &crate::support::files::Chosen,
    key: String,
) -> Result<(), String> {
    let staged = chosen
        .staging_path()
        .ok_or_else(|| gettext("Couldn't save the key"))?;
    let staged = crate::support::runtime::spawn_blocking_tokio(move || {
        use std::io::Write as _;
        crate::support::paths::create_private(&staged)
            .and_then(|mut file| writeln!(file, "{key}"))
            .map_err(|error| {
                crate::logging::warn_err(
                    "failed to remove recovery key staging copy",
                    crate::support::files::remove_if_present(&staged),
                );
                error.to_string()
            })
            .map(|()| staged)
    })
    .await
    .map_err(String::from)
    .flatten()?;
    chosen.settle(&staged).await
}

// The SDK writes an export with the default mode, so restrict it here.
fn restrict_to_owner(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(error) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
            tracing::warn!(%error, "failed to set key export file permissions");
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Passphrase {
    New,
    Existing,
}

const MIN_EXPORT_PASSPHRASE: usize = 8;

pub(super) fn passphrase_ok(kind: Passphrase, first: &str, again: &str) -> bool {
    match kind {
        Passphrase::Existing => !first.is_empty(),
        Passphrase::New => first.chars().count() >= MIN_EXPORT_PASSPHRASE && first == again,
    }
}
