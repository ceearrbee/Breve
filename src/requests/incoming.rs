use adw::prelude::*;
use gettextrs::gettext;
use matrix_sdk::{Client, Room};

use super::context::{fact_row, spaces_label, summary_and_spaces, summary_lines};
use super::user_rows::{add_mutual_rooms, user_id_row};
use super::{action_button, expand_once};
use crate::dialogs::sidebar_window::SidebarWindow;
use crate::matrix::{Knock, SummaryResult};
use crate::support::widgets::{loading_row, name_control, note_row};

pub(crate) fn add_invitations_page(shell: &SidebarWindow, client: &Client) {
    let text = super::PageText {
        group_title: gettext("Pending invites"),
        description: String::new(),
        page_title: gettext("Invites"),
        icon: "mail-unread-symbolic",
    };
    super::add_live_page(shell, client, text, fill_invitations);
}

fn fill_invitations(group: &adw::PreferencesGroup, client: &Client) {
    let mut invites = client.invited_rooms();
    invites.retain(|room| !crate::matrix::invite_dropped(room.room_id().as_str()));
    if invites.is_empty() {
        group.add(&note_row(&gettext("No invites")));
        return;
    }
    let loading = loading_row();
    group.add(&loading);
    // A slow store is waited on for at most [`SPLIT_WAIT`].
    let reads: Vec<_> = invites
        .iter()
        .map(|room| crate::models::invite_risk::stored(room, crate::shell::invite_risk::list_rooms))
        .collect();
    let client = client.clone();
    let group = group.downgrade();
    glib::spawn_future_local(async move {
        let all = futures_util::future::join_all(reads);
        let _ = glib::future_with_timeout(SPLIT_WAIT, all).await;
        // A refill replaced the group, so this fill is stale.
        let Some(group) = group.upgrade().filter(|group| group.parent().is_some()) else {
            return;
        };
        {
            group.remove(&loading);
            let (suspects, plain): (Vec<Room>, Vec<Room>) = invites
                .into_iter()
                .partition(|room| crate::models::invite_risk::is_suspect(room.room_id().as_str()));
            // Invites can come from anyone, so they show a page at a time.
            let make: std::rc::Rc<dyn Fn(&Room) -> gtk::Widget> = {
                let client = client.clone();
                std::rc::Rc::new(move |room: &Room| invitation_row(&client, room).upcast())
            };
            crate::support::paged::append_paged(
                &group,
                std::rc::Rc::new(plain),
                &gettext("Show More Invites"),
                make,
            );
            if !suspects.is_empty() {
                group.add(&suspects_row(client, &suspects));
            }
        }
    });
}

const SPLIT_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

fn suspects_row(client: Client, suspects: &[Room]) -> adw::ExpanderRow {
    let count = u32::try_from(suspects.len()).unwrap_or(u32::MAX);
    let row = adw::ExpanderRow::builder()
        .title(glib::markup_escape_text(&gettext("Possible Spam")))
        .subtitle(glib::markup_escape_text(
            &gettextrs::ngettext(
                "{n} invite from someone who is banned in one of your rooms or on a ban list",
                "{n} invites from people who are banned in one of your rooms or on a ban list",
                count,
            )
            .replace("{n}", &count.to_string()),
        ))
        .build();
    let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
    icon.add_css_class("warning");
    icon.set_accessible_role(gtk::AccessibleRole::Presentation);
    row.add_prefix(&icon);
    super::spam_bulk::attach(&row, &client, suspects);
    let make: std::rc::Rc<dyn Fn(&Room) -> gtk::Widget> =
        std::rc::Rc::new(move |room: &Room| invitation_row(&client, room).upcast());
    crate::support::paged::append_paged(
        &row,
        std::rc::Rc::new(suspects.to_vec()),
        &gettext("Show More Invites"),
        make,
    );
    row
}

#[derive(Clone)]
struct RiskParts {
    mark: gtk::Image,
    line: gtk::MenuButton,
}

impl RiskParts {
    fn new(row: &adw::ExpanderRow) -> Self {
        let mark = gtk::Image::builder()
            .icon_name("dialog-warning-symbolic")
            .css_classes(["warning"])
            .visible(false)
            .build();
        row.add_prefix(&mark);
        let line = crate::shell::invite_risk::line();
        let holder = gtk::ListBoxRow::builder()
            .child(&line)
            .activatable(false)
            .build();
        line.bind_property("visible", &holder, "visible")
            .sync_create()
            .build();
        row.add_row(&holder);
        Self { mark, line }
    }

    fn show(&self, risk: &crate::domain::invite_risk::Risk) {
        crate::shell::invite_risk::show(&self.line, risk);
        let words = risk.line().filter(|_| risk.folds());
        self.mark.set_tooltip_text(words.as_deref());
        if let Some(words) = &words {
            self.mark
                .update_property(&[gtk::accessible::Property::Label(words)]);
        }
        self.mark.set_visible(words.is_some());
    }
}

pub(crate) fn invitation_row(client: &Client, room: &Room) -> adw::ExpanderRow {
    let name = crate::matrix::room_label(room);
    let row = adw::ExpanderRow::builder()
        .title(glib::markup_escape_text(&name))
        .subtitle(glib::markup_escape_text(room.room_id().as_str()))
        .build();

    let join = action_button(&gettext("Join"), false);
    let decline = action_button(&gettext("Decline"), true);
    name_control(&join, &gettext("Join {room}").replace("{room}", &name));
    name_control(
        &decline,
        &gettext("Decline {room}").replace("{room}", &name),
    );
    let button_box = super::response_box();
    button_box.append(&join);
    button_box.append(&decline);
    row.add_suffix(&button_box);
    connect_invite_response(&join, &decline, &row, room, true);
    connect_invite_response(&decline, &join, &row, room, false);

    {
        let sdk = room.clone();
        crate::support::widgets::on_tokio_ok(
            &row,
            async move { crate::matrix::inviter_name(&sdk).await },
            move |row, inviter| {
                if let Some(inviter) = inviter {
                    row.set_subtitle(&glib::markup_escape_text(
                        &gettext("Invited by {user}").replace("{user}", &inviter),
                    ));
                }
            },
        );
    }

    let parts = RiskParts::new(&row);
    {
        let stored =
            crate::models::invite_risk::stored(room, crate::shell::invite_risk::list_rooms);
        let parts = parts.clone();
        glib::spawn_future_local(async move {
            if let Some(stored) = stored.await {
                parts.show(&stored.risk);
            }
        });
    }

    expand_once(&row, {
        let (client, room) = (client.clone(), room.clone());
        move |row| {
            ask_risk(&parts, &room);
            fill_invitation_context(row, &client, &room);
        }
    });
    row
}

fn ask_risk(parts: &RiskParts, room: &Room) {
    let asked = crate::models::invite_risk::asked(room, crate::shell::invite_risk::list_rooms);
    let parts = parts.clone();
    glib::spawn_future_local(async move {
        let Some(asked) = asked.await else {
            return;
        };
        parts.show(&asked.risk);
        if asked.unanswered > 0 {
            let words = unanswered_words(asked.unanswered);
            if asked.risk.line().is_none() {
                crate::shell::invite_risk::show_note(&parts.line, &words);
            } else {
                parts.line.set_tooltip_text(Some(&words));
            }
        }
    });
}

pub(crate) fn unanswered_words(rooms: usize) -> String {
    let n = u32::try_from(rooms).unwrap_or(u32::MAX);
    gettextrs::ngettext("Couldn't check {n} room", "Couldn't check {n} rooms", n)
        .replace("{n}", &n.to_string())
}

fn fill_invitation_context(row: &adw::ExpanderRow, client: &Client, room: &Room) {
    let loading = loading_row();
    row.add_row(&loading);
    let (client, room) = (client.clone(), room.clone());
    glib::spawn_future_local(weak!(row, async move {
        let (summary, spaces) = summary_and_spaces(&client, room.room_id().to_owned()).await;
        let inviter = {
            let sdk = room.clone();
            crate::support::runtime::spawn_tokio(
                async move { crate::matrix::inviter_id(&sdk).await },
            )
            .await
            .unwrap_or_default()
        };
        row.remove(&loading);
        add_summary_rows(&row, summary);
        if let Some(line) = spaces_label(&spaces) {
            row.add_row(&fact_row(&gettext("Spaces"), &line));
        }
        if let Some(inviter) = inviter {
            row.add_row(&user_id_row(&gettext("Invited by"), &inviter));
            add_mutual_rooms(&row, &client, &inviter);
        }
    }));
}

pub(super) fn add_summary_rows(row: &adw::ExpanderRow, summary: SummaryResult) {
    match summary {
        SummaryResult::Summary(summary) => {
            for (title, value) in summary_lines(&summary) {
                row.add_row(&fact_row(&title, &value));
            }
        }
        SummaryResult::Unsupported => {
            row.add_row(&note_row(&super::context::unsupported_label()));
        }
        SummaryResult::Unavailable => {
            row.add_row(&note_row(&super::context::unavailable_label()));
        }
    }
}

// The follow-up in `shell::invite::respond` doesn't need the row. Both buttons wait for the answer,
// or a join and a leave could both go out for one room.
fn connect_invite_response(
    button: &gtk::Button,
    other: &gtk::Button,
    row: &adw::ExpanderRow,
    room: &Room,
    join: bool,
) {
    let (room, row, other) = (room.clone(), row.downgrade(), other.downgrade());
    button.connect_clicked(move |button| {
        let pair = [button.downgrade(), other.clone()];
        if join {
            // Every join path shows the sheet first. No second sheet or decline can start while it
            // shows.
            set_buttons(&pair, false);
            let went = std::rc::Rc::new(std::cell::Cell::new(false));
            let (sent, row, held) = (pair.clone(), row.clone(), room.clone());
            let marked = went.clone();
            let sheet =
                crate::dialogs::join_sheet::present_for_invite(button, &room, move |choices| {
                    marked.set(true);
                    let answer = InviteResponse {
                        join: true,
                        block: false,
                        choices: Some(choices),
                    };
                    send_response(sent.clone(), row.clone(), held.clone(), answer);
                });
            let back = pair.clone();
            match sheet {
                Some(sheet) => {
                    sheet.connect_closed(move |_| {
                        if !went.get() {
                            set_buttons(&back, true);
                        }
                    });
                }
                None => set_buttons(&pair, true),
            }
            return;
        }
        let words =
            crate::shell::invite_risk::DeclinePrompt::for_room(&crate::matrix::room_label(&room));
        set_buttons(&pair, false);
        let (row, sent) = (row.clone(), room.clone());
        crate::shell::invite_risk::decline_dialog(
            button,
            &room,
            words,
            move |answer| match answer {
                Some(block) => {
                    let answer = InviteResponse {
                        join: false,
                        block,
                        choices: None,
                    };
                    send_response(pair.clone(), row.clone(), sent.clone(), answer);
                }
                None => set_buttons(&pair, true),
            },
        );
    });
}

struct InviteResponse {
    join: bool,
    block: bool,
    choices: Option<crate::dialogs::join_sheet::Choices>,
}

fn send_response(
    pair: [glib::WeakRef<gtk::Button>; 2],
    row: glib::WeakRef<adw::ExpanderRow>,
    room: Room,
    answer: InviteResponse,
) {
    let InviteResponse {
        join,
        block,
        choices,
    } = answer;
    set_buttons(&pair, false);
    let reply = crate::shell::invite::Reply::of_click(join);
    glib::spawn_future_local(async move {
        if block {
            let sdk = room.clone();
            let blocked = crate::support::runtime::spawn_tokio(async move {
                match crate::matrix::inviter_id(&sdk).await {
                    Some(inviter) => {
                        crate::matrix::set_ignored(&sdk.client(), inviter.as_str(), true).await
                    }
                    None => false,
                }
            })
            .await
            .unwrap_or(false);
            if !blocked {
                crate::support::widgets::toast_in_active_window(&gettext(
                    "Breve couldn't block the person who invited you",
                ));
            }
        }
        let result = crate::shell::invite::respond(room.clone(), reply).await;
        if let (Ok(()), Some(choices)) = (&result, &choices) {
            crate::dialogs::join_sheet::apply_after_join(room, choices);
        }
        match (result, row.upgrade(), pair[0].upgrade()) {
            (Ok(()), Some(row), _) => settle(&row, join),
            (Err(why), _, Some(button)) => {
                set_buttons(&pair, true);
                let words = crate::shell::invite::failure(join, &why);
                crate::support::widgets::toast_near(&button, &words);
            }
            _ => {}
        }
    });
}

// The pressed button must come first in `pair`, as it takes the focus back.
fn set_buttons(pair: &[glib::WeakRef<gtk::Button>; 2], sensitive: bool) {
    for button in pair.iter().filter_map(glib::WeakRef::upgrade) {
        button.set_sensitive(sensitive);
    }
    if let Some(pressed) = pair[0].upgrade().filter(|_| sensitive) {
        crate::support::widgets::refocus(&pressed);
    }
}

/// Everyone asking to join a room the user is in. Read from the store, so no request is sent.
pub(crate) fn add_knocks_page(shell: &SidebarWindow, client: &Client) {
    let text = super::PageText {
        group_title: gettext("People who asked to join"),
        description: gettext("Requests to join rooms you moderate."),
        page_title: gettext("People Waiting"),
        icon: "system-users-symbolic",
    };
    super::add_live_page(shell, client, text, fill_knocks);
}

fn fill_knocks(group: &adw::PreferencesGroup, client: &Client) {
    let loading = loading_row();
    group.add(&loading);
    let client = client.clone();
    glib::spawn_future_local(glib::clone!(
        #[weak]
        group,
        #[strong]
        loading,
        async move {
            let knocks = {
                let client = client.clone();
                crate::support::runtime::spawn_tokio(async move {
                    crate::matrix::all_knocks(&client).await
                })
                .await
                .unwrap_or_default()
            };
            group.remove(&loading);
            if knocks.is_empty() {
                group.add(&note_row(&gettext("Nobody is waiting")));
                return;
            }
            crate::support::paged::append_paged(
                &group,
                std::rc::Rc::new(knocks),
                &gettext("Show More People"),
                std::rc::Rc::new(move |knock: &crate::matrix::Knock| {
                    knock_row(&client, knock).upcast()
                }),
            );
        }
    ));
}

pub(crate) fn knock_row(client: &Client, knock: &Knock) -> adw::ExpanderRow {
    let name = crate::contacts::display_name(knock.user_id.as_str(), &knock.display_name);
    let row = adw::ExpanderRow::builder()
        .title(glib::markup_escape_text(&name))
        .subtitle(glib::markup_escape_text(&knock.room_name))
        .build();

    let room = crate::matrix::room_by_id(client, &knock.room_id);
    match room {
        Some(room) if knock.can_accept || knock.can_decline => {
            let button_box = super::response_box();
            row.add_suffix(&button_box);
            if knock.can_accept {
                let accept = action_button(&gettext("Invite"), false);
                button_box.append(&accept);
                super::knock::connect_knock_response(
                    &accept,
                    &row,
                    &room,
                    &knock.user_id,
                    true,
                    |row, _| {
                        settle_knock(row, true);
                    },
                );
            }
            if knock.can_decline {
                let decline = action_button(&gettext("Decline"), true);
                button_box.append(&decline);
                super::knock::connect_knock_response(
                    &decline,
                    &row,
                    &room,
                    &knock.user_id,
                    false,
                    |row, sent| {
                        if sent {
                            settle_knock(row, false);
                        } else {
                            super::settle_answered(row);
                        }
                    },
                );
            }
        }
        _ => row.add_row(&note_row(&gettext(
            "You don't have permission to answer this",
        ))),
    }

    if let Some(reason) = &knock.reason {
        row.add_row(&fact_row(&gettext("Message"), reason));
    }
    row.add_row(&user_id_row(&gettext("User ID"), &knock.user_id));

    let (client, user_id) = (client.clone(), knock.user_id.clone());
    expand_once(&row, move |row| add_mutual_rooms(row, &client, &user_id));
    row
}

fn settle_knock(row: &adw::ExpanderRow, invited: bool) {
    row.set_subtitle(&if invited {
        gettext("You invited them")
    } else {
        gettext("You declined")
    });
    row.set_sensitive(false);
}

fn settle(row: &adw::ExpanderRow, joined: bool) {
    row.set_subtitle(&if joined {
        gettext("You joined")
    } else {
        gettext("You declined")
    });
    row.set_sensitive(false);
}

#[cfg(test)]
mod tests {

    use matrix_sdk_test::InvitedRoomBuilder;

    use super::*;

    fn button_named(widget: &gtk::Widget, label: &str) -> Option<gtk::Button> {
        if let Some(button) = widget.downcast_ref::<gtk::Button>() {
            if button.label().as_deref() == Some(label) {
                return Some(button.clone());
            }
        }
        let mut child = widget.first_child();
        while let Some(next) = child {
            if let Some(found) = button_named(&next, label) {
                return Some(found);
            }
            child = next.next_sibling();
        }
        None
    }

    // Invite rows built inside `expander`, not counting `expander` itself.
    fn rows_of(expander: &adw::ExpanderRow) -> usize {
        fn count(widget: &gtk::Widget) -> usize {
            let mut found = 0;
            let mut child = widget.first_child();
            while let Some(next) = child {
                found += if next.is::<adw::ExpanderRow>() {
                    1
                } else {
                    count(&next)
                };
                child = next.next_sibling();
            }
            found
        }
        count(expander.upcast_ref())
    }

    #[test]
    fn invite_flood_builds_one_page() {
        skip_without_gtk!();
        let context = glib::MainContext::new();
        let total = crate::domain::paging::PAGE + 5;
        let (_server, client) = context.block_on(crate::test_support::on_runtime(async move {
            let (server, client) = crate::test_support::mock_client().await;
            server
                .mock_sync()
                .ok_and_run(&client, |builder| {
                    for n in 0..total {
                        let id =
                            matrix_sdk::ruma::OwnedRoomId::try_from(format!("!spam{n}:localhost"))
                                .expect("a room id");
                        builder.add_invited_room(InvitedRoomBuilder::new(&id));
                    }
                })
                .await;
            (server, client)
        }));
        let suspects = client.invited_rooms();
        assert_eq!(suspects.len(), total);
        let row = suspects_row(client.clone(), &suspects);
        assert_eq!(rows_of(&row), crate::domain::paging::PAGE, "one page built");
    }

    #[test]
    fn invite_answer_disables_buttons() {
        skip_without_gtk!();
        let context = glib::MainContext::new();
        let (_server, client, room) = context.block_on(crate::test_support::on_runtime(async {
            let (server, client) = crate::test_support::mock_client().await;
            let id = matrix_sdk::ruma::room_id!("!invited:localhost");
            server.sync_room(&client, InvitedRoomBuilder::new(id)).await;
            let room = client.get_room(id).expect("the invited room");
            (server, client, room)
        }));
        let row = invitation_row(&client, &room);
        let join = button_named(row.upcast_ref(), "Join").expect("a Join button");
        let decline = button_named(row.upcast_ref(), "Decline").expect("a Decline button");
        let name = crate::matrix::room_label(&room);
        assert_eq!(
            join.tooltip_text().as_deref(),
            Some(&*format!("Join {name}"))
        );
        assert_eq!(
            decline.tooltip_text().as_deref(),
            Some(&*format!("Decline {name}"))
        );
        join.emit_clicked();
        assert!(
            !join.is_sensitive() && !decline.is_sensitive(),
            "both buttons disabled"
        );
        let answer = InviteResponse {
            join: true,
            block: false,
            choices: None,
        };
        send_response(
            [join.downgrade(), decline.downgrade()],
            row.downgrade(),
            room.clone(),
            answer,
        );
        assert!(!join.is_sensitive() && !decline.is_sensitive());
        // The homeserver has no join endpoint here and the answer fails.
        assert!(
            crate::test_support::pump_until(|| join.is_sensitive() && decline.is_sensitive()),
            "failure re-enables buttons"
        );
        decline.emit_clicked();
        assert!(!join.is_sensitive() && !decline.is_sensitive());
    }
}
