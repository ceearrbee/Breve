use adw::prelude::*;
use gettextrs::gettext;

use super::parental_page::Tab;
use crate::support::parent_lock;

#[derive(Clone)]
pub(super) struct Protection {
    row: adw::ActionRow,
    button: gtk::Button,
}

impl Protection {
    pub(super) fn group(
        tab_slot: &std::rc::Rc<std::cell::OnceCell<Tab>>,
    ) -> (adw::PreferencesGroup, Self) {
        let row = adw::ActionRow::new();
        let button = gtk::Button::builder().valign(gtk::Align::Center).build();
        row.add_suffix(&button);
        let slot = tab_slot.clone();
        button.connect_clicked(move |button| {
            if let Some(tab) = slot.get() {
                toggle(button.upcast_ref(), tab.clone());
            }
        });
        let group = adw::PreferencesGroup::builder()
            .title(gettext("Administrator Protection"))
            .build();
        group.add(&row);
        (group, Self { row, button })
    }

    pub(super) fn show(&self, protected: bool) {
        if protected {
            self.row
                .set_title(&gettext("Protected by an Administrator"));
            self.row.set_subtitle(&gettext(
                "Deleting Breve's keyring item no longer turns the limits off. \
                 To change or remove the parent password, remove the protection first.",
            ));
            self.button.set_label(&gettext("Remove…"));
        } else {
            self.row.set_title(&gettext("Not Protected"));
            self.row.set_subtitle(&gettext(
                "Anyone who can use this computer account can delete the limits. \
                 An administrator password stops that.",
            ));
            self.button.set_label(&gettext("Protect…"));
        }
    }
}

fn toggle(anchor: &gtk::Widget, tab: Tab) {
    let protected = parent_lock::is_protected();
    let anchor = anchor.clone();
    glib::spawn_future_local(async move {
        let done = if protected {
            parent_lock::unprotect().await
        } else {
            parent_lock::protect().await
        };
        if let Err(parent_lock::NotDone::Failed(error)) = done {
            tracing::info!(%error, "pkexec didn't write the anchor; showing the command");
            let command = if protected {
                Some(parent_lock::remove_command())
            } else {
                parent_lock::protect_command()
            };
            if let Some(command) = command {
                show_command(&anchor, &command, tab.clone());
            }
        }
        tab.refresh();
    });
}

fn show_command(anchor: &gtk::Widget, command: &str, tab: Tab) {
    let dialog = adw::AlertDialog::builder()
        .heading(gettext("Run This as an Administrator"))
        .body(gettext(
            "Open a terminal, paste this command, and enter the administrator password. \
             Breve checks for the change when this closes.",
        ))
        .build();
    let text = gtk::Label::builder()
        .label(command)
        .selectable(true)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::Char)
        .css_classes(["monospace", "card"])
        .build();
    // A response closes the dialog, so Copy is a button of its own.
    let copy = gtk::Button::builder()
        .label(gettext("Copy"))
        .halign(gtk::Align::Center)
        .margin_top(12)
        .css_classes(["pill"])
        .build();
    let owned = command.to_owned();
    copy.connect_clicked(move |button| button.clipboard().set_text(&owned));
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    box_.append(&text);
    box_.append(&copy);
    dialog.set_extra_child(Some(&box_));
    dialog.add_responses(&[("done", &gettext("Done"))]);
    dialog.connect_response(None, move |_, _| {
        let tab = tab.clone();
        glib::spawn_future_local(async move {
            parent_lock::load().await;
            tab.refresh();
        });
    });
    dialog.present(Some(anchor));
}
