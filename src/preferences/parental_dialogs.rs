use adw::prelude::*;
use gettextrs::gettext;

use super::parental_page::{check_pair, Tab};
use crate::support::parent_lock;
use crate::support::password_dialog::{field_list, password_row, problem_label};

pub(super) fn change_password(anchor: &gtk::Widget) {
    let first = password_row(&gettext("New password"));
    let again = password_row(&gettext("Repeat the password"));
    let problem = problem_label();
    let password = first.clone();
    let toast_at = anchor.clone();
    let dialog = crate::support::widgets::confirm_dialog(
        &gettext("Change the Parent Password?"),
        "",
        &gettext("Change"),
        adw::ResponseAppearance::Suggested,
        move || {
            let password = password.text().to_string();
            glib::spawn_future_local(async move {
                if let Err(error) = parent_lock::set_password(password).await {
                    tracing::warn!(%error, "changing the parent password failed");
                    crate::support::widgets::toast_near(
                        &toast_at,
                        &gettext("The password wasn't saved"),
                    );
                }
            });
        },
    );
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    box_.append(&field_list(&[first.upcast_ref(), again.upcast_ref()]));
    box_.append(&problem);
    dialog.set_extra_child(Some(&box_));
    dialog.set_response_enabled("confirm", false);
    check_pair(
        &first,
        &again,
        &problem,
        weak!(dialog, move |ready| dialog
            .set_response_enabled("confirm", ready)),
    );
    dialog.present(Some(anchor));
}

pub(super) fn remove_password(anchor: &gtk::Widget, tab: Tab) {
    let toast_at = anchor.clone();
    let dialog = crate::support::widgets::confirm_dialog(
        &gettext("Remove the Parent Password?"),
        &gettext("Every limit is lifted, and invites reach this account again."),
        &gettext("Remove"),
        adw::ResponseAppearance::Destructive,
        move || {
            glib::spawn_future_local(async move {
                if let Err(error) = parent_lock::remove().await {
                    tracing::warn!(%error, "removing the parent password failed");
                    crate::support::widgets::toast_near(
                        &toast_at,
                        &gettext("The password wasn't removed"),
                    );
                }
                tab.refresh();
            });
        },
    );
    dialog.present(Some(anchor));
}
