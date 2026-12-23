//! A sidebar walk finds each page by its icon, which is language-independent.

use gettextrs::gettext;

use crate::onboarding::walks::WalkId;

pub(crate) fn walk_title(id: WalkId) -> String {
    match id {
        WalkId::Home => gettext("Home"),
        WalkId::Conversation => gettext("The conversation window"),
        WalkId::RoomSettings => gettext("Room settings"),
        WalkId::Settings => gettext("Settings"),
        WalkId::Requests => gettext("Requests"),
    }
}

pub(crate) fn walk_offer(id: WalkId) -> String {
    let again = gettext("Replay this anytime from Learn Breve in Help.");
    format!("{} {again}", walk_summary(id))
}

pub(crate) fn walk_summary(id: WalkId) -> String {
    match id {
        WalkId::Home => gettext(
            "A central reference page, find your unread messages, missed invites, highlights, and \
             more.",
        ),
        WalkId::Conversation => gettext(
            "Discover the various parts of the conversation window, including the side panel, the \
             room menu and the composer features.",
        ),
        WalkId::RoomSettings => gettext(
            "See all the Room Settings, who can join, the notifications, the room look and feel, \
             and role powers.",
        ),
        WalkId::Settings => gettext(
            "The settings menu, where you can modify Breve's look, feel, notifications, layout, \
             and privacy settings.",
        ),
        WalkId::Requests => gettext(
            "Explore the four lists in Requests: sent and received invites and requests to join.",
        ),
    }
}

type Page = (&'static str, String, String);

pub(crate) fn sidebar_pages(id: WalkId) -> Vec<Page> {
    match id {
        WalkId::RoomSettings => room_settings_pages(),
        WalkId::Settings => [account_pages(), settings_pages()].concat(),
        WalkId::Requests => requests_pages(),
        WalkId::Home | WalkId::Conversation => Vec::new(),
    }
}

fn room_settings_pages() -> Vec<Page> {
    vec![
        (
            "dialog-information-symbolic",
            gettext("General"),
            gettext(
                "Edit the room's name, topic, and picture, your room profile, and your power level.",
            ),
        ),
        (
            "system-lock-screen-symbolic",
            gettext("Access and Moderation"),
            gettext(
                "Manage join rules, history visibility, encryption, and the moderation bot.",
            ),
        ),
        (
            "preferences-system-notifications-symbolic",
            gettext("Notifications"),
            gettext("Select when this room sends notifications."),
        ),
        (
            "applications-graphics-symbolic",
            gettext("Look and Reading"),
            gettext(
                "Customize text size, colors, skin, background, room events, and link previews for \
                 this room.",
            ),
        ),
        (
            "system-users-symbolic",
            gettext("People and Permissions"),
            gettext(
                "View members by role, manage muted and banned users, and set permissions for \
                 each setting.",
            ),
        ),
    ]
}

fn settings_pages() -> Vec<Page> {
    vec![
        (
            "preferences-system-symbolic",
            gettext("General"),
            gettext(
                "Set startup and quit behavior, keyboard shortcuts, and updates.",
            ),
        ),
        (
            "preferences-desktop-appearance-symbolic",
            gettext("Appearance"),
            gettext(
                "Customize skin, colors, text size, and message style with a live preview.",
            ),
        ),
        (
            "view-grid-symbolic",
            gettext("Layout"),
            gettext(
                "Set window layout, tabs, and the member list.",
            ),
        ),
        (
            "view-list-symbolic",
            gettext("Buddy List"),
            gettext("Group the buddy list and choose the marks on its rows."),
        ),
        (
            "preferences-system-notifications-symbolic",
            gettext("Notifications"),
            gettext(
                "Set notification triggers, highlight keywords, sounds, and homeserver notification rules.",
            ),
        ),
        (
            "breve-conversation-symbolic",
            gettext("Conversations"),
            gettext(
                "Set unread scroll position, media autoplay, room events, and the composer.",
            ),
        ),
        (
            "preferences-system-privacy-symbolic",
            gettext("Privacy and Network"),
            gettext(
                "Control read receipts, typing indicators, search providers, and proxy settings.",
            ),
        ),
        (
            "help-about-symbolic",
            gettext("Advanced"),
            gettext("View logs, diagnostics for bug reports, and raw message source."),
        ),
    ]
}

fn account_pages() -> Vec<Page> {
    vec![
        (
            "avatar-default-symbolic",
            gettext("Account"),
            gettext(
                "Manage your display name, avatar, email addresses, phone numbers, password, and \
                 account deactivation.",
            ),
        ),
        (
            "computer-symbolic",
            gettext("Devices"),
            gettext("View devices signed into your account, verify them, or sign them out."),
        ),
        (
            "channel-secure-symbolic",
            gettext("Encryption"),
            gettext(
                "Manage device verification, recovery keys, encryption keys, and blocked users.",
            ),
        ),
    ]
}

fn requests_pages() -> Vec<Page> {
    vec![
        (
            "mail-unread-symbolic",
            gettext("Invites"),
            gettext("Pending invites to join or decline."),
        ),
        (
            "system-users-symbolic",
            gettext("People Waiting"),
            gettext("Users requesting to join rooms you moderate."),
        ),
        (
            "mail-send-symbolic",
            gettext("Asked to Join"),
            gettext("Rooms you asked to join."),
        ),
        (
            "contact-new-symbolic",
            gettext("You Invited"),
            gettext("Pending invites you sent."),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onboarding::walks::ALL_WALKS;

    #[test]
    fn settings_walk_starts_account_pages() {
        let titles: Vec<String> = sidebar_pages(WalkId::Settings)
            .into_iter()
            .take(3)
            .map(|(_, title, _)| title)
            .collect();
        assert_eq!(titles, ["Account", "Devices", "Encryption"]);
    }

    #[test]
    fn every_walk_has_title_offer() {
        for id in ALL_WALKS {
            assert!(!walk_title(id).trim().is_empty(), "{id:?}");
            assert!(walk_offer(id).starts_with(&walk_summary(id)), "{id:?}");
            assert!(walk_offer(id).contains("Learn Breve"), "{id:?}");
        }
    }

    // A page whose icon is missing from its window gives no step and ends the walk early.
    #[test]
    fn every_sidebar_page_in_window() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let source = |files: &[&str]| -> String {
            files
                .iter()
                .map(|file| std::fs::read_to_string(root.join(file)).expect("a source"))
                .collect()
        };
        for (id, files) in [
            (WalkId::RoomSettings, &["room_settings.blp"][..]),
            (
                WalkId::Settings,
                &["preferences.blp", "account_settings.blp"][..],
            ),
            (
                WalkId::Requests,
                &["requests/incoming.rs", "requests/outgoing.rs"][..],
            ),
        ] {
            let text = source(files);
            let pages = sidebar_pages(id);
            assert!(pages.len() >= 3, "{id:?} has {} pages", pages.len());
            for (icon, title, body) in pages {
                assert!(
                    text.contains(&format!("\"{icon}\"")),
                    "{id:?}: no page {icon}"
                );
                assert!(
                    text.contains(&format!("\"{title}\"")),
                    "{id:?}: no title {title}"
                );
                assert!(!body.trim().is_empty());
            }
        }
    }
}
