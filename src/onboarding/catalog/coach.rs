use gettextrs::gettext;

use crate::onboarding::eligibility::CoachStep;

pub(crate) struct CoachCopy {
    pub(crate) step: CoachStep,
    pub(crate) title: String,
    pub(crate) body: String,
}

pub(crate) fn coach_copy() -> Vec<CoachCopy> {
    let mut copy = list_copy();
    copy.extend(window_copy());
    copy
}

fn entry(step: CoachStep, title: String, body: String) -> CoachCopy {
    CoachCopy { step, title, body }
}

fn list_copy() -> Vec<CoachCopy> {
    vec![
        entry(
            CoachStep::BuddyList,
            gettext("Your conversations"),
            gettext(
                "Each row is a direct message or a room. Bold names and badges show unread \
                 messages. Select a row to open it.",
            ),
        ),
        entry(
            CoachStep::NewConversation,
            gettext("Start a conversation"),
            gettext("Start a direct message, or create or join a room."),
        ),
        entry(
            CoachStep::SearchField,
            gettext("Search Chats"),
            gettext("Type a name to filter the list."),
        ),
        entry(
            CoachStep::IdentityHeader,
            gettext("Your name and picture"),
            gettext(
                "Other people see your display name and picture. Select your picture to modify \
                 your account.",
            ),
        ),
        entry(
            CoachStep::RecoveryKey,
            gettext("Keep your encrypted messages"),
            gettext(
                "A recovery key unlocks your encrypted messages on new devices. Create one here \
                 or enter an existing key.",
            ),
        ),
        entry(
            CoachStep::IconStrip,
            gettext("The icon strip"),
            gettext(
                "Filter by Home, all chats, people, favorites, or unread. Select a space below to \
                 show only its rooms.",
            ),
        ),
        entry(
            CoachStep::SortOrder,
            gettext("Sort the list"),
            gettext("Sort by recent activity, name, or change their read state."),
        ),
        entry(
            CoachStep::Presence,
            gettext("Change your account state."),
            gettext("Change your availability, view your saved messages."),
        ),
    ]
}

fn window_copy() -> Vec<CoachCopy> {
    vec![
        entry(
            CoachStep::HomeSpaces,
            gettext("Your spaces"),
            gettext(
                "Spaces group related rooms together. Select a space chip to filter unread \
                 messages to that space.",
            ),
        ),
        entry(
            CoachStep::HomeWaiting,
            gettext("Unread summary"),
            gettext(
                "Shows how many conversations have unread activity. Use Open Next Unread to jump \
                 to the top item, or reorder the list with the menu.",
            ),
        ),
        entry(
            CoachStep::HomePeople,
            gettext("Your people"),
            gettext(
                "Direct messages with unread activity, showing status and active calls. Rooms \
                 appear below.",
            ),
        ),
        entry(
            CoachStep::RoomSearch,
            gettext("Search and History"),
            gettext("Search messages in this conversation."),
        ),
        entry(
            CoachStep::PanelsButton,
            gettext("Side Panel"),
            gettext("View this room's members, threads, and pinned messages."),
        ),
        entry(
            CoachStep::RoomMenu,
            gettext("Room Menu"),
            gettext(
                "Access Search and History, Files and Widgets, Invite People, and Room Settings.",
            ),
        ),
        entry(
            CoachStep::Composer,
            gettext("Write a message"),
            gettext("Press Enter to send. Type @ to mention someone or / for slash commands."),
        ),
        entry(
            CoachStep::ExpressionButton,
            gettext("Emoji, GIFs, and stickers"),
            gettext("Insert emoji, GIFs, stickers, or web search results."),
        ),
        entry(
            CoachStep::MainMenu,
            gettext("Settings and help"),
            gettext(
                "Open Profiles, Settings, or Help, or sign out. Help includes the full manual and \
                 lets you replay any tour.",
            ),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onboarding::eligibility::ALL_STEPS;

    #[test]
    fn every_step_has_one_entry() {
        let copy = coach_copy();
        assert_eq!(copy.len(), ALL_STEPS.len());
        for step in ALL_STEPS {
            let matches = copy.iter().filter(|entry| entry.step == step).count();
            assert_eq!(matches, 1, "{step:?} has {matches} entries");
            let entry = copy.iter().find(|entry| entry.step == step).unwrap();
            assert!(!entry.title.trim().is_empty(), "{step:?} has no title");
            assert!(!entry.body.trim().is_empty(), "{step:?} has no body");
        }
    }

    // A new user doesn't know the shortcuts yet and a shortcut on a one-control card is noise.
    #[test]
    fn no_coach_mark_names_shortcut() {
        for entry in coach_copy() {
            assert!(!entry.body.contains("Ctrl"), "{:?}", entry.step);
        }
    }
}
