use gettextrs::gettext;

use super::*;
use crate::dialogs::encryption_explained::{aim, learn_button};
use crate::domain::trust_text::{learn_more, Topic};
use crate::models::Trust;

impl ChatRow {
    pub(super) fn follow_utd_help(&self) {
        self.imp().utd_help_button.connect_label_notify(|button| {
            if button.label().is_some_and(|label| label == learn_more()) {
                aim(button, Topic::Warnings);
                button.set_tooltip_text(None);
            } else {
                button.set_action_target_value(None);
                button.set_action_name(Some("app.security"));
                button.set_tooltip_text(Some(&gettext(
                    "Verify this device or enter your recovery key to read these messages",
                )));
            }
        });
    }

    pub(in crate::chat) fn refresh_trust(&self, item: &TimelineItemObject) {
        let imp = self.imp();
        let trust = if matches!(item.kind(), ItemKind::Message | ItemKind::Poll) {
            item.trust()
        } else {
            Trust::None
        };
        let words = trust.words();
        let warning = trust.is_warning();
        if warning {
            self.ensure_trust_line();
        }
        if let Some((line, label)) = imp.trust_line.borrow().as_ref() {
            line.set_visible(warning);
            if warning {
                label.set_label(words.as_deref().unwrap_or_default());
            }
        }
        let quiet = trust == Trust::NotGuaranteed;
        if quiet {
            self.ensure_trust_icon();
        }
        if let Some(icon) = imp.trust_icon.borrow().as_ref() {
            icon.set_visible(quiet);
            if quiet {
                icon.set_tooltip_text(words.as_deref());
                icon.update_property(&[gtk::accessible::Property::Label(
                    words.as_deref().unwrap_or_default(),
                )]);
            }
        }
    }

    pub(crate) fn hide_trust_button(&self) {
        if let Some((line, _)) = self.imp().trust_line.borrow().as_ref() {
            line.last_child()
                .inspect(|button| button.set_visible(false));
        }
    }

    fn ensure_trust_line(&self) {
        let imp = self.imp();
        if imp.trust_line.borrow().is_some() {
            return;
        }
        let line = adw::WrapBox::builder()
            .child_spacing(6)
            .css_classes(["trust-warning"])
            .build();
        let words = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.set_halign(imp.edited_label.halign());
        let icon = gtk::Image::from_icon_name("security-low-symbolic");
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        let label = gtk::Label::new(None);
        label.set_wrap(true);
        label.set_xalign(0.0);
        label.add_css_class("caption");
        words.append(&icon);
        words.append(&label);
        line.append(&words);
        line.append(&learn_button(Topic::Warnings));
        let edited = imp.edited_label.get();
        if let Some(column) = edited.parent().and_downcast::<gtk::Box>() {
            column.insert_child_after(&line, Some(&edited));
        }
        imp.trust_line.replace(Some((line, label)));
    }

    fn ensure_trust_icon(&self) {
        let imp = self.imp();
        if imp.trust_icon.borrow().is_some() {
            return;
        }
        let icon = gtk::Image::from_icon_name("security-medium-symbolic");
        icon.add_css_class("dimmed");
        icon.add_css_class("trust-note");
        icon.set_valign(gtk::Align::End);
        icon.set_margin_bottom(2);
        imp.message_box
            .insert_child_after(&icon, Some(&*imp.content_overlay));
        imp.trust_icon.replace(Some(icon));
    }
}
