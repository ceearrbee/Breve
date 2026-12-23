use gettextrs::gettext;

use crate::onboarding::examples;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TourSection {
    Overview,
    BuddyListAndHome,
    Conversations,
    AccountAndSettings,
}

impl TourSection {
    pub(crate) fn title(self) -> String {
        gettext(match self {
            Self::Overview => "Overview",
            Self::BuddyListAndHome => "Buddy List and Home",
            Self::Conversations => "Conversations",
            Self::AccountAndSettings => "Account and Settings",
        })
    }
}

pub(crate) struct TourPage {
    pub(crate) id: &'static str,
    pub(crate) section: TourSection,
    pub(crate) example: fn() -> gtk::Widget,
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) help: &'static str,
    pub(crate) actions: Vec<PageAction>,
}

pub(crate) struct PageAction {
    pub(crate) label: String,
    pub(crate) action_name: &'static str,
    pub(crate) suggested: bool,
}

fn page(
    id: &'static str,
    section: TourSection,
    example: fn() -> gtk::Widget,
    help: &'static str,
    title: String,
    body: String,
) -> TourPage {
    TourPage {
        id,
        section,
        example,
        title,
        body,
        help,
        actions: Vec::new(),
    }
}

pub(crate) fn pages() -> Vec<TourPage> {
    let mut pages = vec![page(
        "overview",
        TourSection::Overview,
        examples::tour_overview,
        "window-tour",
        gettext("Window Overview"),
        gettext(
            "Breve pairs a classic buddy list with tabs or separate windows for each conversation.",
        ),
    )];
    pages.extend(list_chapters());
    pages.extend(conversation_chapters());
    pages.extend(account_chapters());
    pages
}

fn list_chapters() -> Vec<TourPage> {
    vec![
        page(
            "buddy-list",
            TourSection::BuddyListAndHome,
            examples::buddy_list,
            "buddy-list#rows",
            gettext("Your conversations"),
            gettext(
                "Each row is a direct message or a room. Bold names and counts mark unread \
                 messages, while quiet chats fade back. Sort by recent activity or by name.",
            ),
        ),
        page(
            "rail",
            TourSection::BuddyListAndHome,
            examples::icon_strip,
            "buddy-list#rail",
            gettext("The icon strip"),
            gettext(
                "Use the icon strip to filter conversations. Your spaces appear below the \
                 filters. Select a space to show only its rooms.",
            ),
        ),
        page(
            "fold",
            TourSection::BuddyListAndHome,
            examples::collapse,
            "buddy-list#fold",
            gettext("Resize the buddy list"),
            gettext(
                "Drag the edge of the list to step through three widths: full names, avatars \
                 with unread counts, or icons only.",
            ),
        ),
        page(
            "account",
            TourSection::BuddyListAndHome,
            examples::account,
            "buddy-list#you",
            gettext("Your profile and status"),
            gettext(
                "Set your presence (Available, Away, or Hidden) and status message at the top of \
                 the list. View your signed-in devices on the Devices page in Settings.",
            ),
        ),
        page(
            "home",
            TourSection::BuddyListAndHome,
            examples::home,
            "home",
            gettext("Home"),
            gettext(
                "Home gathers pending requests and unread conversations in one place. Open it \
                 from the top of the icon strip.",
            ),
        ),
        page(
            "start",
            TourSection::BuddyListAndHome,
            examples::start,
            "getting-started#start-chat",
            gettext("Start a conversation"),
            gettext(
                "Use the plus button at the top of the list to message someone, create a room or \
                 space, or join by address.",
            ),
        ),
    ]
}

fn conversation_chapters() -> Vec<TourPage> {
    vec![
        page(
            "windows-and-tabs",
            TourSection::Conversations,
            examples::tabs,
            "conversations#tabs",
            gettext("Windows and tabs"),
            gettext(
                "Each conversation opens in a tab. Drag any tab out to detach it into its own \
                 window.",
            ),
        ),
        page(
            "panels",
            TourSection::Conversations,
            examples::panels,
            "panels",
            gettext("Side panel"),
            gettext(
                "Open the side panel from the header bar to browse members, threads, and pinned \
                 messages alongside the chat.",
            ),
        ),
        page(
            "composer",
            TourSection::Conversations,
            examples::composer,
            "composer#write",
            gettext("Write a message"),
            gettext(
                "Press Enter to send, @ to mention someone, or / for slash commands. Use the \
                 toolbar buttons to format text, attach files, or start a poll.",
            ),
        ),
        page(
            "expression",
            TourSection::Conversations,
            examples::expression,
            "composer#expression",
            gettext("Emoji, GIFs, stickers, and search"),
            gettext(
                "Insert emoji, GIFs, and stickers, or search the web for links and images from \
                 one menu.",
            ),
        ),
        page(
            "attachments",
            TourSection::Conversations,
            examples::attachments,
            "composer#attach",
            gettext("Send images and files"),
            gettext(
                "Drop files, paste images, or use the attach button. You can review and remove \
                 items before sending.",
            ),
        ),
        page(
            "reactions",
            TourSection::Conversations,
            examples::reactions,
            "conversations#answer",
            gettext("React and reply"),
            gettext(
                "Hover over a message to react, reply, or open its menu to edit, forward, copy, \
                 pin, or delete.",
            ),
        ),
        page(
            "threads",
            TourSection::Conversations,
            examples::threads,
            "rooms-spaces-threads#threads",
            gettext("Threads"),
            gettext(
                "Threads keep replies organized in a side panel. Select the reply count under a \
                 message to open its thread.",
            ),
        ),
        page(
            "find",
            TourSection::Conversations,
            examples::find,
            "conversations#find",
            gettext("Search and History"),
            gettext(
                "Search within a conversation or across all rooms, or jump to a specific date. \
                 Cached messages remain searchable offline.",
            ),
        ),
    ]
}

fn account_chapters() -> Vec<TourPage> {
    vec![
        page(
            "people",
            TourSection::AccountAndSettings,
            examples::people,
            "people",
            gettext("People"),
            gettext(
                "Select an avatar to open a profile, set private nicknames and notes, or link \
                 multiple accounts for the same contact.",
            ),
        ),
        page(
            "room-settings",
            TourSection::AccountAndSettings,
            examples::room_settings,
            "room-settings",
            gettext("Room settings"),
            gettext(
                "Configure each room's details, access rules, notifications, appearance, and \
                 permissions. Moderators can manage bans and log moderation reasons.",
            ),
        ),
        TourPage {
            id: "encryption",
            section: TourSection::AccountAndSettings,
            example: examples::encryption,
            title: gettext("End-to-end encryption"),
            body: gettext(
                "Messages are end-to-end encrypted so only participants can read them. Create and \
                 save a recovery key to unlock message history on new devices.",
            ),
            help: "encryption",
            actions: vec![PageAction {
                label: gettext("Create a Recovery Key"),
                action_name: "app.security",
                suggested: false,
            }],
        },
        page(
            "notifications",
            TourSection::AccountAndSettings,
            examples::notifications,
            "notifications",
            gettext("Notifications and sounds"),
            gettext(
                "Customize notifications globally or per room, set highlight keywords, and choose \
                 sounds for different events.",
            ),
        ),
        TourPage {
            id: "make-it-yours",
            section: TourSection::AccountAndSettings,
            example: examples::make_it_yours,
            title: gettext("Customize appearance"),
            body: gettext(
                "Choose a window layout, skin, message style, and interface size in Settings. \
                 Rooms can also use custom colors and backgrounds.",
            ),
            help: "appearance",
            actions: vec![PageAction {
                label: gettext("Choose a Layout"),
                action_name: "app.choose-layout",
                suggested: false,
            }],
        },
        page(
            "words",
            TourSection::AccountAndSettings,
            examples::words,
            "window-tour#words",
            gettext("Matrix terms"),
            gettext("Key terms used on the Matrix network."),
        ),
        TourPage {
            id: "help",
            section: TourSection::AccountAndSettings,
            example: examples::help,
            title: gettext("Settings and help"),
            body: gettext(
                "Open the main menu for Profiles, Settings, and Help. Use Help to read the manual \
                 or replay tours. Press Ctrl+? for keyboard shortcuts.",
            ),
            help: "index",
            actions: vec![PageAction {
                label: gettext("Open Settings"),
                action_name: "app.preferences",
                suggested: true,
            }],
        },
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::onboarding::eligibility::{CHAPTERS, OVERVIEW};

    #[test]
    fn every_page_has_identifier() {
        let pages = pages();
        let ids: BTreeSet<&str> = pages.iter().map(|page| page.id).collect();
        assert_eq!(ids.len(), pages.len());
    }

    // A coach mark falls back to its chapter and each chapter must be here.
    #[test]
    fn pages_are_overview_then_chapters() {
        let ids: Vec<&str> = pages().iter().map(|page| page.id).collect();
        assert_eq!(ids[0], OVERVIEW);
        assert_eq!(&ids[1..], &CHAPTERS);
    }

    #[test]
    fn every_help_link_resolves() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("help/C");
        for page in pages() {
            let (file, section) = page
                .help
                .split_once('#')
                .map_or((page.help, None), |(file, section)| (file, Some(section)));
            let source = std::fs::read_to_string(root.join(format!("{file}.page")))
                .unwrap_or_else(|_| panic!("{}: no help page {file}", page.id));
            if let Some(section) = section {
                assert!(
                    source.contains(&format!("<section id=\"{section}\"")),
                    "{}: no section {section} in {file}",
                    page.id
                );
            }
        }
    }

    #[test]
    fn last_page_offers_action() {
        let pages = pages();
        let last = pages.last().expect("the tour has pages");
        let suggested = last
            .actions
            .iter()
            .filter(|action| action.suggested)
            .count();
        assert_eq!(suggested, 1, "one suggested button");
    }

    #[test]
    fn every_action_is_app_action() {
        for page in pages() {
            for action in &page.actions {
                assert!(!action.label.trim().is_empty(), "{}", page.id);
                assert!(action.action_name.starts_with("app."), "{}", page.id);
            }
        }
    }

    #[test]
    fn no_page_is_blank() {
        for page in pages() {
            assert!(!page.title.trim().is_empty(), "{} has no title", page.id);
            assert!(!page.body.trim().is_empty(), "{} has no body", page.id);
        }
    }
}
