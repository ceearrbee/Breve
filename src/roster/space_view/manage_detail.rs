use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use super::SpaceView;
use crate::domain::space_manage::{self, Mark};

thread_local! {
    static BANNING: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::default();
}

struct Banning(String);

impl Banning {
    fn start(user: &str) -> Option<Self> {
        BANNING
            .with_borrow_mut(|banning| banning.insert(user.to_owned()))
            .then(|| Self(user.to_owned()))
    }
}

impl Drop for Banning {
    fn drop(&mut self) {
        BANNING.with_borrow_mut(|banning| banning.remove(&self.0));
    }
}

impl SpaceView {
    fn open_detail(&self, title: &str, subtitle: &str) -> gtk::ListBox {
        let imp = self.imp();
        crate::support::widgets::empty_box(&imp.detail_box);
        let heading = crate::support::widgets::heading_label(title, 2);
        heading.set_xalign(0.0);
        heading.add_css_class("title-3");
        imp.detail_box.append(&heading);
        if !subtitle.is_empty() {
            let line = gtk::Label::builder()
                .label(subtitle)
                .xalign(0.0)
                .css_classes(["dimmed"])
                .build();
            imp.detail_box.append(&line);
        }
        let list = crate::support::widgets::boxed_list();
        imp.detail_box.append(&list);
        imp.manage_stack.set_visible_child_name("detail");
        list
    }

    pub(super) fn show_user(&self, user: &str) {
        let Some(data) = self.imp().manage.borrow().clone() else {
            return;
        };
        let name = data
            .rooms
            .iter()
            .find_map(|room| room.marks.get(user).map(|(name, _)| name.clone()))
            .unwrap_or_else(|| user.to_owned());
        let list = self.open_detail(&name, user);
        for room in &data.rooms {
            let Some((_, mark)) = room.marks.get(user) else {
                continue;
            };
            let line = if *mark == Mark::Banned {
                let ban = room.bans.iter().find(|ban| ban.user == user);
                let by = ban.map(|ban| ban.by.clone()).unwrap_or_default();
                match ban.and_then(|ban| ban.reason.clone()) {
                    Some(reason) => gettext("Banned by {by}: {reason}")
                        .replace("{by}", &by)
                        .replace("{reason}", &reason),
                    None => gettext("Banned by {by} (no reason given)").replace("{by}", &by),
                }
            } else {
                mark.words()
            };
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&room.name))
                .subtitle(glib::markup_escape_text(&line))
                .build();
            list.append(&row);
        }
        let targets = space_manage::ban_targets(&data.rooms, user);
        if targets.can.is_empty() {
            return;
        }
        let button = gtk::Button::builder()
            .label(gettext("Ban from All Space Rooms…"))
            .halign(gtk::Align::End)
            .css_classes(["destructive-action"])
            .build();
        let (user, name) = (user.to_owned(), name);
        button.connect_clicked(weak!(self as view, move |_| view
            .confirm_ban_all(&user, &name, &targets)));
        self.imp().detail_box.append(&button);
    }

    pub(super) fn show_room(&self, id: &str) {
        let Some(data) = self.imp().manage.borrow().clone() else {
            return;
        };
        let Some(room) = data.rooms.iter().find(|room| room.id == id).cloned() else {
            return;
        };
        let list = self.open_detail(
            &room.name,
            &crate::domain::counts::people(room.member_total),
        );
        let risks: Vec<String> = space_manage::risks(&room)
            .into_iter()
            .map(space_manage::Risk::words)
            .collect();
        let fact = |title: String, value: String| {
            adw::ActionRow::builder()
                .title(title)
                .subtitle(glib::markup_escape_text(&value))
                .css_classes(["property"])
                .build()
        };
        if !risks.is_empty() {
            list.append(&fact(gettext("Risks"), risks.join(" · ")));
        }
        if let Some(version) = &room.version {
            list.append(&fact(gettext("Room version"), version.clone()));
        }
        let names = |users: Vec<&String>| {
            users
                .into_iter()
                .filter_map(|user| room.marks.get(user).map(|(name, _)| name.clone()))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let banned_here: Vec<&String> = room
            .marks
            .iter()
            .filter(|(user, (_, mark))| {
                *mark == Mark::Banned && in_another(&data.rooms, &room.id, user)
            })
            .map(|(user, _)| user)
            .collect();
        if !banned_here.is_empty() {
            list.append(&fact(
                gettext("Banned here, but a member of another room in the space"),
                names(banned_here),
            ));
        }
        let open = gtk::Button::builder()
            .label(gettext("Open Room Settings"))
            .halign(gtk::Align::End)
            .build();
        let id = room.id.clone();
        open.connect_clicked(weak!(self as view, move |_| {
            let room = view.roster().and_then(|roster| {
                roster
                    .room_objects(&std::iter::once(id.clone()).collect())
                    .remove(&id)
            });
            if let Some(room) = room {
                crate::room_settings::RoomSettingsWindow::default().present(&view, &room);
            }
        }));
        self.imp().detail_box.append(&open);
    }

    fn confirm_ban_all(&self, user: &str, name: &str, targets: &space_manage::BanTargets) {
        let body = space_manage::ban_body(name, targets);
        let reason = gtk::Entry::builder()
            .placeholder_text(gettext("Reason (optional)"))
            .build();
        let delete = gtk::CheckButton::with_label(&gettext("Also delete this person's messages"));
        let extra = gtk::Box::new(gtk::Orientation::Vertical, 6);
        extra.append(&reason);
        extra.append(&delete);
        let heading = gettext("Ban {name} in the Space?").replace("{name}", name);
        let verb =
            gettext("Ban in {count} Rooms").replace("{count}", &targets.can.len().to_string());
        let (user, rooms, name) = (user.to_owned(), targets.can.clone(), name.to_owned());
        let dialog = crate::support::widgets::confirm_dialog(
            &heading,
            &body,
            &verb,
            adw::ResponseAppearance::Destructive,
            glib::clone!(
                #[weak(rename_to = view)]
                self,
                #[weak]
                reason,
                #[weak]
                delete,
                move || {
                    let text = reason.text().trim().to_owned();
                    let reason = (!text.is_empty()).then_some(text);
                    let ban = BanAll {
                        reason,
                        redact: delete.is_active(),
                    };
                    view.ban_all(&user, &name, rooms.clone(), ban);
                }
            ),
        );
        dialog.set_extra_child(Some(&extra));
        dialog.present(Some(self));
    }

    fn ban_all(&self, user: &str, name: &str, rooms: Vec<String>, ban: BanAll) {
        let Some(client) = self.shown_sdk_space().map(|space| space.client()) else {
            return;
        };
        let Some(banning) = Banning::start(user) else {
            crate::support::widgets::toast_near(self, &gettext("Banning in progress"));
            return;
        };
        let (user, name) = (user.to_owned(), name.to_owned());
        let asked = rooms.clone();
        let held = ban.clone();
        let target = user.clone();
        let gone_name = name.clone();
        let session = crate::matrix::current_session_generation();
        // The bans go on if the page closes, and the result still reaches the user.
        crate::support::widgets::after_request(
            self,
            crate::support::runtime::spawn_tokio(async move {
                crate::matrix::ban_in_rooms(&client, &target, &rooms, ban.reason, ban.redact).await
            }),
            move |view, outcome| {
                drop(banning);
                if !crate::matrix::session_is(session) {
                    return;
                }
                if let Ok(outcome) = outcome {
                    view.report_ban_result(&user, &name, &asked, &outcome, held);
                }
            },
            move |outcome| {
                if !crate::matrix::session_is(session) {
                    return;
                }
                if let Ok(outcome) = outcome {
                    crate::support::widgets::toast_in_active_window(&ban_summary(
                        &gone_name, &outcome,
                    ));
                }
            },
        );
    }

    fn report_ban_result(
        &self,
        user: &str,
        name: &str,
        asked: &[String],
        outcome: &crate::matrix::BanOutcome,
        ban: BanAll,
    ) {
        let refused = &outcome.refused;
        if outcome.undeleted > 0 {
            crate::support::widgets::toast_near(
                self,
                &gettext("The homeserver didn't delete {count} of the messages.")
                    .replace("{count}", &outcome.undeleted.to_string()),
            );
        }
        let done = asked.len() - refused.len();
        if refused.is_empty() {
            crate::support::widgets::toast_near(
                self,
                &gettext("Banned {name} in {count} rooms.")
                    .replace("{name}", name)
                    .replace("{count}", &done.to_string()),
            );
        } else {
            let names = self.room_names(refused).join(", ");
            let dialog = adw::AlertDialog::new(
                Some(
                    &gettext("Banned in {done} of {all} Rooms")
                        .replace("{done}", &done.to_string())
                        .replace("{all}", &asked.len().to_string()),
                ),
                Some(&gettext("The ban didn't go through in: {rooms}.").replace("{rooms}", &names)),
            );
            dialog.add_response("again", &gettext("Try Again"));
            dialog.add_response("close", &gettext("Close"));
            dialog.set_default_response(Some("close"));
            dialog.set_close_response("close");
            let (user, name, refused) = (user.to_owned(), name.to_owned(), refused.clone());
            dialog.connect_response(
                Some("again"),
                weak!(self as view, move |_, _| view.ban_all(
                    &user,
                    &name,
                    refused.clone(),
                    ban.clone()
                )),
            );
            dialog.present(Some(self));
        }
        let space = self.imp().space.borrow().clone();
        if let Some(space) = space {
            self.start_manage(&space, true);
        }
    }

    fn room_names(&self, ids: &[String]) -> Vec<String> {
        let data = self.imp().manage.borrow().clone();
        ids.iter()
            .map(|id| {
                data.as_ref()
                    .and_then(|data| data.rooms.iter().find(|room| &room.id == id))
                    .map_or_else(|| id.clone(), |room| room.name.clone())
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
struct BanAll {
    reason: Option<String>,
    redact: bool,
}

fn in_another(rooms: &[space_manage::RoomFacts], here: &str, user: &str) -> bool {
    rooms.iter().any(|room| {
        room.id != here
            && room
                .marks
                .get(user)
                .is_some_and(|(_, mark)| matches!(mark, Mark::Power | Mark::Member | Mark::Muted))
    })
}

fn ban_summary(name: &str, outcome: &crate::matrix::BanOutcome) -> String {
    let refused = outcome.refused.len();
    let mut words = if refused == 0 {
        crate::support::i18n::fill(&gettext("Banned {name}."), &[("{name}", name)])
    } else {
        let words = crate::support::i18n::ngettext(
            "The ban of {name} didn't go through in {n} room.",
            "The ban of {name} didn't go through in {n} rooms.",
            refused,
        );
        // `{n}` is set already. One pass keeps a name that holds braces as it is.
        crate::support::i18n::fill(&words, &[("{name}", name)])
    };
    if outcome.undeleted > 0 {
        words.push(' ');
        words.push_str(
            &gettext("The homeserver didn't delete {count} of the messages.")
                .replace("{count}", &outcome.undeleted.to_string()),
        );
    }
    words
}

#[cfg(test)]
mod tests {
    #[test]
    fn second_ban_same_user_waits() {
        let first = super::Banning::start("@spam:example.org").expect("the first ban");
        assert!(super::Banning::start("@spam:example.org").is_none());
        assert!(super::Banning::start("@other:example.org").is_some());
        drop(first);
        assert!(super::Banning::start("@spam:example.org").is_some());
    }

    #[test]
    fn closed_page_reports_ban() {
        let outcome = |refused: usize, undeleted: usize| crate::matrix::BanOutcome {
            refused: vec!["!r:example.org".to_owned(); refused],
            undeleted,
        };
        assert_eq!(super::ban_summary("Sam", &outcome(0, 0)), "Banned Sam.");
        assert_eq!(
            super::ban_summary("Sam", &outcome(2, 0)),
            "The ban of Sam didn't go through in 2 rooms."
        );
        assert_eq!(
            super::ban_summary("{n}", &outcome(1, 0)),
            "The ban of {n} didn't go through in 1 room."
        );
        assert_eq!(
            super::ban_summary("Sam", &outcome(0, 3)),
            "Banned Sam. The homeserver didn't delete 3 of the messages."
        );
    }
}
