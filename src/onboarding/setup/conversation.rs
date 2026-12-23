use adw::prelude::*;
use gettextrs::gettext;

use super::ui::{clamp, column, heading, task_row};
use super::OnboardingSetup;

fn launcher_row(title: &str, subtitle: &str, icon: &str, action: &'static str) -> adw::ActionRow {
    let row = task_row(title, subtitle, move |row| {
        let Ok((name, target)) = gtk::gio::Action::parse_detailed_name(action) else {
            return;
        };
        crate::logging::warn_err(
            "setup action not found",
            gtk::prelude::WidgetExt::activate_action(row, &name, target.as_ref()),
        );
    });
    row.add_prefix(&gtk::Image::from_icon_name(icon));
    if let Some(limit) = crate::support::advanced::launcher_limit(action) {
        crate::support::advanced::hide_while_blocked(&row, limit);
    }
    row
}

fn share_row(user_id: matrix_sdk::ruma::OwnedUserId) -> adw::ActionRow {
    let row = task_row(
        &gettext("Share your link"),
        &gettext("People with a Matrix account can use it to message you"),
        move |row| crate::dialogs::share_link::present_own(row, &user_id),
    );
    row.add_prefix(&gtk::Image::from_icon_name("insert-link-symbolic"));
    row
}

impl OnboardingSetup {
    pub(super) fn conversation_page(&self) -> gtk::Widget {
        let page = column(16);
        page.append(&heading(&gettext("Start or join a conversation")));

        let client = self.client();
        let invites = client.as_ref().map(super::invites_of).unwrap_or_default();

        if let (Some(client), false) = (client.as_ref(), invites.is_empty()) {
            let list = crate::support::widgets::boxed_list();
            for room in invites.iter().take(3) {
                list.append(&crate::requests::incoming::invitation_row(client, room));
            }
            if invites.len() > 3 {
                let overflow = launcher_row(
                    &crate::support::i18n::fill(
                        &gettext("View all {count} invites in Requests"),
                        &[("{count}", &invites.len().to_string())],
                    ),
                    &gettext("Review pending invites and requests to join"),
                    "breve-requests-symbolic",
                    "app.requests",
                );
                list.append(&overflow);
            }
            page.append(&list);
        }

        let start = crate::support::widgets::boxed_list();
        start.append(&launcher_row(
            &gettext("New Direct Message"),
            &gettext("Start a one-on-one conversation"),
            "chat-message-new-symbolic",
            "app.new-dm",
        ));
        start.append(&launcher_row(
            &gettext("Join a Room"),
            &gettext("Browse public rooms or enter a room address"),
            "system-search-symbolic",
            "app.join-room",
        ));
        if let Some(user_id) = client.as_ref().and_then(matrix_sdk::Client::user_id) {
            start.append(&share_row(user_id.to_owned()));
        }
        page.append(&start);

        let parents = crate::support::widgets::boxed_list();
        parents.append(&launcher_row(
            &gettext("Setting this up for a child?"),
            &gettext("Set a parent password and limits in Parental Controls"),
            "system-lock-screen-symbolic",
            "app.preferences-page::parental",
        ));
        crate::support::advanced::track(&parents, || !crate::support::parent_lock::is_set());
        page.append(&parents);
        clamp(&page, 560)
    }
}
