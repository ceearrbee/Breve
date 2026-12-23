use adw::prelude::*;
use adw::subclass::prelude::*;

use super::RoomSettingsWindow;
use crate::matrix::{Access, RoomAliases, ServerAcl};

pub(super) struct Section<T> {
    from: Option<T>,
    groups: Vec<adw::PreferencesGroup>,
}

impl<T> Default for Section<T> {
    fn default() -> Self {
        Self {
            from: None,
            groups: Vec::new(),
        }
    }
}

impl<T: Clone + PartialEq> Section<T> {
    pub(super) fn forget(&mut self) {
        self.from = None;
    }

    /// Removing the old groups can replace the groups below, so `before` runs after the removal.
    pub(super) fn show(
        &mut self,
        page: &adw::PreferencesPage,
        value: &T,
        before: impl FnOnce() -> Option<adw::PreferencesGroup>,
        build: impl FnOnce() -> Vec<adw::PreferencesGroup>,
    ) -> Option<adw::PreferencesGroup> {
        if self.from.as_ref() != Some(value) {
            for group in self.groups.drain(..) {
                page.remove(&group);
            }
            self.groups = build();
            let at = before().and_then(|before| super::group_index(page, &before));
            for (offset, group) in self.groups.iter().enumerate() {
                match at {
                    Some(at) => page.insert(group, at + i32::try_from(offset).unwrap_or(0)),
                    None => page.add(group),
                }
            }
            self.from = Some(value.clone());
        }
        self.groups.first().cloned()
    }
}

#[derive(Default)]
pub(super) struct Built {
    pub(super) access: Section<Access>,
    pub(super) addresses: Section<RoomAliases>,
    pub(super) servers: Section<ServerAcl>,
}

impl Built {
    pub(super) fn is_empty(&self) -> bool {
        self.access.groups.is_empty()
    }
}

fn row_titled(widget: &gtk::Widget, title: &str) -> Option<adw::PreferencesRow> {
    if let Some(row) = widget.downcast_ref::<adw::PreferencesRow>() {
        if row.title() == title {
            return Some(row.clone());
        }
    }
    let mut child = widget.first_child();
    while let Some(next) = child {
        if let Some(row) = row_titled(&next, title) {
            return Some(row);
        }
        child = next.next_sibling();
    }
    None
}

impl RoomSettingsWindow {
    pub(super) fn restore_access_rows(&self) {
        self.imp().access_built.borrow_mut().access.forget();
        self.set_access_busy(true);
        self.load_access();
    }

    /// Call before the page is disabled, which drops the focus.
    pub(super) fn note_access_focus(&self) {
        if let Some(title) = self.focused_row_title(&self.imp().access_page) {
            self.imp().access_focus.replace(Some(title));
        }
    }

    pub(super) fn restore_access_focus(&self) {
        let page = self.imp().access_page.get();
        if !page.is_sensitive() {
            return;
        }
        if let Some(title) = self.imp().access_focus.take() {
            self.focus_row_titled(&page, &title);
        }
    }

    pub(super) fn focused_row_title(&self, page: &adw::PreferencesPage) -> Option<String> {
        let focus =
            gtk::prelude::GtkWindowExt::focus(self).filter(|focus| focus.is_ancestor(page))?;
        let row = focus
            .clone()
            .downcast::<adw::PreferencesRow>()
            .ok()
            .or_else(|| {
                focus
                    .ancestor(adw::PreferencesRow::static_type())
                    .and_downcast()
            })?;
        Some(row.title().into())
    }

    pub(super) fn focus_row_titled(&self, page: &adw::PreferencesPage, title: &str) -> bool {
        gtk::prelude::GtkWindowExt::focus(self).is_none()
            && row_titled(page.upcast_ref(), title).is_some_and(|row| row.grab_focus())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_read_after_removal() {
        skip_without_gtk!();
        let page = adw::PreferencesPage::new();
        let [first, second, below] = std::array::from_fn(|_| adw::PreferencesGroup::new());
        let mut section = Section::default();
        section.show(&page, &1, || None, || vec![first.clone()]);
        // The removal of `first` replaces the group below, as the moderation groups do.
        section.show(
            &page,
            &2,
            || {
                assert!(super::super::group_index(&page, &first).is_none());
                page.add(&below);
                Some(below.clone())
            },
            || vec![second.clone()],
        );
        assert_eq!(page.group(0), Some(second));
        assert_eq!(page.group(1), Some(below));
    }
}
