use adw::prelude::*;
use gettextrs::gettext;

use super::sized;
use crate::domain::user_trust::{device_subtitle, TrustState, UserDevice};
use crate::models::Trust;
use crate::shell::samples;

fn list(rows: &[adw::ActionRow]) -> gtk::Widget {
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    for row in rows {
        list.append(row);
    }
    sized(&samples::framed(&list))
}

fn shield(state: TrustState) -> gtk::Image {
    let icon = gtk::Image::new();
    icon.set_icon_name(state.icon());
    if let Some(tone) = state.tone() {
        icon.add_css_class(tone);
    }
    icon
}

pub(crate) fn verified_contact() -> gtk::Widget {
    let row = |name: String, state: TrustState| {
        let row = adw::ActionRow::builder()
            .title(&name)
            .subtitle(state.note())
            .build();
        row.add_prefix(&adw::Avatar::new(32, Some(&name), true));
        row.add_suffix(&shield(state));
        row
    };
    list(&[
        row(gettext("Priya Shah"), TrustState::Verified),
        row(gettext("Sam Okafor"), TrustState::Unverified),
    ])
}

pub(crate) fn trusted_devices() -> gtk::Widget {
    let row = |id: &str, name: String, verified: bool, current: bool| {
        let device = UserDevice {
            id: id.to_owned(),
            name,
            verified,
            current,
        };
        let row = adw::ActionRow::builder()
            .title(&device.name)
            .subtitle(device_subtitle(&device))
            .build();
        row.add_suffix(&shield(if verified {
            TrustState::Verified
        } else {
            TrustState::Unverified
        }));
        row
    };
    list(&[
        row("KQZLWVXB", gettext("Laptop"), true, true),
        row("HGTRPMNC", gettext("Phone"), false, false),
    ])
}

pub(crate) fn recovery_key() -> gtk::Widget {
    let row = adw::ActionRow::builder()
        .title(gettext("Recovery key"))
        .subtitle("EsTc 9mWn 4bQx …")
        .css_classes(["property"])
        .build();
    row.add_prefix(&gtk::Image::from_icon_name("dialog-password-symbolic"));
    list(&[row])
}

pub(crate) fn trust_warning() -> gtk::Widget {
    sized(&samples::message_with_trust(Trust::UnsignedDevice))
}
