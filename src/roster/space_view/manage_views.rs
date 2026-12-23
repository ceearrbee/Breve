use gettextrs::gettext;
use std::collections::BTreeMap;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::gio;

use super::SpaceView;
use crate::domain::space_manage::{self, Mark, RoomFacts};

type Text = fn(&RoomFacts) -> String;

fn table_columns() -> Vec<(String, Text, bool)> {
    vec![
        (gettext("Room"), |r| r.name.clone(), true),
        (gettext("People"), |r| r.member_total.to_string(), true),
        (gettext("Who can join"), |r| join_words(r), true),
        (
            gettext("Encrypted"),
            |r| match r.encrypted {
                Some(true) => gettext("Yes"),
                Some(false) => gettext("No"),
                None => gettext("Unknown"),
            },
            false,
        ),
        (gettext("Admins"), admins, false),
        (gettext("Bans"), |r| r.bans.len().to_string(), false),
        (
            gettext("Version"),
            |r| r.version.clone().unwrap_or_default(),
            false,
        ),
    ]
}

fn join_words(room: &RoomFacts) -> String {
    use crate::domain::directory::JoinRule;
    match room.join {
        JoinRule::Public => gettext("Anyone"),
        JoinRule::Invite => gettext("Invite only"),
        JoinRule::Knock => gettext("Ask to join"),
        JoinRule::Restricted => gettext("Members of a space"),
        JoinRule::KnockRestricted => gettext("Space members, or ask to join"),
        JoinRule::Unknown => gettext("Unknown"),
    }
}

fn admins(room: &RoomFacts) -> String {
    room.marks
        .values()
        .filter(|(_, mark)| *mark == Mark::Power)
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn grid_rows(rooms: &[RoomFacts]) -> Vec<(String, String, Vec<Option<Mark>>)> {
    let mut people: BTreeMap<String, String> = BTreeMap::new();
    for room in rooms {
        for (user, (name, _)) in &room.marks {
            people.entry(user.clone()).or_insert_with(|| name.clone());
        }
    }
    let mut out: Vec<(String, String, Vec<Option<Mark>>)> = people
        .into_iter()
        .map(|(user, name)| {
            let marks = rooms
                .iter()
                .map(|room| room.marks.get(&user).map(|(_, mark)| *mark))
                .collect();
            (user, name, marks)
        })
        .collect();
    out.sort_by_cached_key(|(_, name, _)| crate::support::casefold::key(name));
    out
}

#[expect(clippy::expect_used, reason = "build invariant")]
fn text_factory(text: impl Fn(&glib::Object) -> String + 'static) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let label = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        item.downcast_ref::<gtk::ListItem>()
            .expect("a list item")
            .set_child(Some(&label));
    });
    factory.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("a list item");
        let (Some(object), Some(label)) = (item.item(), item.child().and_downcast::<gtk::Label>())
        else {
            return;
        };
        label.set_label(&text(&object));
    });
    factory
}

impl SpaceView {
    #[expect(clippy::expect_used, reason = "build invariant")]
    pub(super) fn fill_rooms_table(&self, rooms: &[RoomFacts]) {
        let table = self.imp().rooms_table.get();
        for column in table
            .columns()
            .iter::<gtk::ColumnViewColumn>()
            .flatten()
            .collect::<Vec<_>>()
        {
            table.remove_column(&column);
        }
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        for room in rooms {
            store.append(&glib::BoxedAnyObject::new(room.clone()));
        }
        let menu = gio::Menu::new();
        let group = gio::SimpleActionGroup::new();
        for (index, (title, text, shown)) in table_columns().into_iter().enumerate() {
            let factory = text_factory(move |object| {
                let boxed = object
                    .downcast_ref::<glib::BoxedAnyObject>()
                    .expect("a room");
                text(&boxed.borrow::<RoomFacts>())
            });
            let column = gtk::ColumnViewColumn::new(Some(&title), Some(factory));
            column.set_visible(shown);
            column.set_resizable(true);
            column.set_expand(index == 0);
            if index > 0 {
                let name = format!("column-{index}");
                let action = gio::PropertyAction::new(&name, &column, "visible");
                group.add_action(&action);
                menu.append(Some(&title), Some(&format!("table.{name}")));
            }
            column.set_header_menu(Some(&menu));
            table.append_column(&column);
        }
        table.insert_action_group("table", Some(&group));
        table.set_model(Some(&gtk::NoSelection::new(Some(store))));
    }

    #[expect(clippy::expect_used, reason = "build invariant")]
    pub(super) fn fill_member_grid(&self, rooms: &[RoomFacts]) {
        let grid = self.imp().member_grid.get();
        for column in grid
            .columns()
            .iter::<gtk::ColumnViewColumn>()
            .flatten()
            .collect::<Vec<_>>()
        {
            grid.remove_column(&column);
        }
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        for row in grid_rows(rooms) {
            store.append(&glib::BoxedAnyObject::new(row));
        }
        let person = text_factory(|object| {
            let boxed = object
                .downcast_ref::<glib::BoxedAnyObject>()
                .expect("a person");
            boxed
                .borrow::<(String, String, Vec<Option<Mark>>)>()
                .1
                .clone()
        });
        let column = gtk::ColumnViewColumn::new(Some(&gettext("Person")), Some(person));
        column.set_expand(true);
        grid.append_column(&column);
        for (index, room) in rooms.iter().enumerate() {
            let room_name = room.name.clone();
            let factory = gtk::SignalListItemFactory::new();
            factory.connect_setup(|_, item| {
                let label = gtk::Label::new(None);
                label.add_css_class("grid-mark");
                item.downcast_ref::<gtk::ListItem>()
                    .expect("a list item")
                    .set_child(Some(&label));
            });
            factory.connect_bind(move |_, item| {
                let item = item.downcast_ref::<gtk::ListItem>().expect("a list item");
                let (Some(object), Some(label)) =
                    (item.item(), item.child().and_downcast::<gtk::Label>())
                else {
                    return;
                };
                let boxed = object
                    .downcast_ref::<glib::BoxedAnyObject>()
                    .expect("a person");
                let row = boxed.borrow::<(String, String, Vec<Option<Mark>>)>();
                let mark = row.2.get(index).copied().flatten();
                label.set_label(mark.map_or("", Mark::shape));
                for class in ["mark-power", "mark-banned"] {
                    label.remove_css_class(class);
                }
                match mark {
                    Some(Mark::Power) => label.add_css_class("mark-power"),
                    Some(Mark::Banned) => label.add_css_class("mark-banned"),
                    _ => {}
                }
                label.update_property(&[gtk::accessible::Property::Label(
                    &space_manage::cell_name(&row.1, &room_name, mark),
                )]);
            });
            let column = gtk::ColumnViewColumn::new(Some(&room.name), Some(factory));
            column.set_fixed_width(96);
            grid.append_column(&column);
        }
        grid.set_model(Some(&gtk::NoSelection::new(Some(store))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::directory::JoinRule;

    fn room(name: &str, marks: &[(&str, &str, Mark)]) -> RoomFacts {
        RoomFacts {
            id: format!("!{name}"),
            name: name.to_owned(),
            member_total: 1,
            join: JoinRule::Invite,
            encrypted: Some(true),
            version: None,
            can_ban: true,
            members_read: true,
            outranks: std::collections::BTreeSet::default(),
            marks: marks
                .iter()
                .map(|(user, name, mark)| ((*user).to_owned(), ((*name).to_owned(), *mark)))
                .collect(),
            bans: Vec::new(),
        }
    }

    #[test]
    fn grid_has_row_per_user() {
        let rooms = vec![
            room(
                "Dice",
                &[
                    ("@s:example.org", "spamcat", Mark::Banned),
                    ("@alice:example.org", "Ana", Mark::Power),
                ],
            ),
            room("Board", &[("@s:example.org", "spamcat", Mark::Member)]),
        ];
        let rows = grid_rows(&rooms);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1, "Ana", "by name");
        assert_eq!(rows[0].2, [Some(Mark::Power), None]);
        assert_eq!(rows[1].2, [Some(Mark::Banned), Some(Mark::Member)]);
    }

    #[test]
    fn table_starts_with_three_columns() {
        let shown = table_columns()
            .iter()
            .filter(|(_, _, shown)| *shown)
            .count();
        assert_eq!(shown, 3);
        let r = room(
            "Dice",
            &[
                ("@alice:example.org", "Ana", Mark::Power),
                ("@k:example.org", "Kim", Mark::Member),
            ],
        );
        assert_eq!(admins(&r), "Ana");
        assert_eq!(join_words(&r), "Invite only");
    }
}
