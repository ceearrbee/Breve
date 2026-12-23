use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use super::RoomSettingsWindow;

impl RoomSettingsWindow {
    pub(super) fn set_capabilities(&self, caps: &crate::matrix::RoomCapabilities) {
        let group = &self.imp().caps_group;
        for old in self.imp().caps_rows.take() {
            group.remove(&old);
        }
        let level = if caps.level == i64::MAX {
            "∞".to_owned()
        } else {
            caps.level.to_string()
        };
        let header = adw::ActionRow::builder()
            .title(gettext("Level and role"))
            .subtitle(format!(
                "{level} · {}",
                crate::domain::roles::label(caps.role)
            ))
            .css_classes(["property"])
            .build();
        group.add(&header);

        let grid = gtk::Grid::builder()
            .row_spacing(10)
            .column_spacing(24)
            .column_homogeneous(true)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        for (i, cap) in caps.caps.iter().enumerate() {
            let col = i32::try_from(i % 2).unwrap_or(0);
            let row = i32::try_from(i / 2).unwrap_or(0);
            grid.attach(&capability_cell(cap.label, cap.can), col, row, 1, 1);
        }
        group.add(&grid);
        self.imp()
            .caps_rows
            .replace(vec![header.upcast(), grid.upcast()]);
    }
}

fn capability_cell(label: &str, can: bool) -> gtk::Box {
    let cell = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let mark = gtk::Label::new(Some(if can { "✓" } else { "✗" }));
    mark.update_property(&[gtk::accessible::Property::Label(&if can {
        gettext("You can")
    } else {
        gettext("You can't")
    })]);
    mark.add_css_class(if can { "success" } else { "dimmed" });
    mark.set_width_chars(1);
    let text = gtk::Label::builder()
        .label(gettext(label))
        .xalign(0.0)
        .hexpand(true)
        .wrap(true)
        .build();
    if !can {
        text.add_css_class("dimmed");
    }
    cell.append(&mark);
    cell.append(&text);
    cell
}

#[cfg(test)]
mod tests {
    use adw::prelude::*;
    use adw::subclass::prelude::*;

    #[test]
    fn second_run_replaces_rows() {
        skip_without_gtk!();
        let window: super::RoomSettingsWindow = glib::Object::new();
        let caps = crate::matrix::RoomCapabilities {
            level: 0,
            role: crate::matrix::power::Role::Member,
            caps: Vec::new(),
        };
        window.set_capabilities(&caps);
        let first = window.imp().caps_rows.borrow().clone();
        window.set_capabilities(&caps);
        assert!(
            first.iter().all(|old| old.parent().is_none()),
            "old rows stayed"
        );
        assert_eq!(window.imp().caps_rows.borrow().len(), 2);
    }
}
