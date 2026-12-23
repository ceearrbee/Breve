use adw::prelude::*;
use gettextrs::gettext;

use super::{open_menu, padded, sized, text};
use crate::shell::samples;

pub(crate) fn people() -> gtk::Widget {
    let column = padded(gtk::Orientation::Vertical, 8);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let name = gettext("Priya Shah");
    top.append(&adw::Avatar::new(56, Some(&name), true));
    let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
    words.set_valign(gtk::Align::Center);
    words.append(&text(&name, &["title-4"]));
    words.append(&text("@priya:example.org", &["caption", "dimmed"]));
    words.append(&text(
        &format!("🌱 {}", gettext("Back on Monday")),
        &["caption"],
    ));
    top.append(&words);
    column.append(&top);
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    for (title, value) in [
        (gettext("Nickname"), gettext("Priya from design")),
        (gettext("Note"), gettext("We met at the spring meetup.")),
        (gettext("Rooms in common"), gettext("Book Club, Work")),
    ] {
        list.append(
            &adw::ActionRow::builder()
                .title(title)
                .subtitle(value)
                .build(),
        );
    }
    column.append(&list);
    sized(&samples::framed(&column))
}

pub(crate) fn encryption() -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bar.set_margin_top(4);
    bar.set_margin_bottom(10);
    bar.set_margin_start(12);
    let lock = gtk::Image::from_icon_name("channel-secure-symbolic");
    lock.add_css_class("breve-ink");
    bar.append(&lock);
    bar.append(&text(&gettext("Write an encrypted message…"), &["dimmed"]));
    column.append(&samples::conversation(&samples::CONVERSATION[..2]));
    column.append(&bar);
    sized(&column)
}

pub(crate) fn notifications() -> gtk::Widget {
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    for (title, subtitle, on) in [
        (gettext("Direct messages"), gettext("Every message"), true),
        (gettext("Rooms"), gettext("Only mentions"), true),
        (
            gettext("Mention sound"),
            gettext("Play a sound when mentioned"),
            true,
        ),
        (
            gettext("Notification keywords"),
            gettext("slides, Thursday"),
            false,
        ),
    ] {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(subtitle)
            .build();
        if on {
            let switch = gtk::Switch::new();
            switch.set_active(true);
            switch.set_valign(gtk::Align::Center);
            row.add_suffix(&switch);
        }
        list.append(&row);
    }
    let frame = samples::framed(&list);
    frame.remove_css_class("view");
    sized(&frame)
}

const PICTURE_SLOT: i32 = 200;

pub(crate) fn make_it_yours() -> gtk::Widget {
    let column = padded(gtk::Orientation::Vertical, 10);
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    for layout in crate::onboarding::layouts::LAYOUTS {
        let row = adw::ActionRow::builder()
            .title(layout.title())
            .subtitle(layout.body())
            .activatable(false)
            .build();
        let slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
        slot.set_width_request(PICTURE_SLOT);
        slot.set_valign(gtk::Align::Center);
        slot.set_margin_top(4);
        slot.set_margin_bottom(4);
        slot.append(&crate::onboarding::layout_choice::picture(layout.id));
        row.add_prefix(&slot);
        list.append(&row);
    }
    column.append(&list);
    let skins = gtk::Grid::builder()
        .column_homogeneous(true)
        .column_spacing(8)
        .row_spacing(2)
        .build();
    for (index, (skin, look)) in [
        ("Breve", gettext("Rounded with motion")),
        ("GNOME", gettext("Native GNOME style")),
        ("Aero", gettext("Windows 7 glass")),
    ]
    .into_iter()
    .enumerate()
    {
        let index = i32::try_from(index).unwrap_or_default();
        let pill = gtk::Button::with_label(skin);
        pill.add_css_class("pill");
        skins.attach(&pill, index, 0, 1, 1);
        let caption = text(&look, &["caption", "dimmed"]);
        caption.set_xalign(0.5);
        caption.set_justify(gtk::Justification::Center);
        skins.attach(&caption, index, 1, 1, 1);
    }
    column.append(&skins);
    sized(&samples::framed(&column))
}

pub(crate) fn words() -> gtk::Widget {
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    for (term, meaning) in [
        (gettext("Room"), gettext("A group conversation.")),
        (
            gettext("Space"),
            gettext("A collection of rooms, such as for a team or club."),
        ),
        (
            gettext("Direct message"),
            gettext("A private one-on-one conversation."),
        ),
        (
            gettext("Homeserver"),
            gettext("The server hosting your account, such as matrix.org."),
        ),
        (
            gettext("Recovery key"),
            gettext("A secret key that unlocks your encrypted history on new devices."),
        ),
        (
            gettext("Verify"),
            gettext("Confirm that a device belongs to you or someone you trust."),
        ),
    ] {
        let row = adw::ActionRow::builder()
            .title(term)
            .subtitle(meaning)
            .activatable(false)
            .focusable(false)
            .build();
        list.append(&row);
    }
    sized(&list)
}

pub(crate) fn help() -> gtk::Widget {
    open_menu(
        "open-menu-symbolic",
        &gettext("Main menu"),
        &[
            ("system-users-symbolic", gettext("Profiles…")),
            ("emblem-system-symbolic", gettext("Settings")),
            ("help-about-symbolic", gettext("Help")),
        ],
    )
}
