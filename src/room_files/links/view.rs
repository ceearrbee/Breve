use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use crate::matrix::FileSort;
use crate::room_files::{Chip, RoomFilesView};

pub(in crate::room_files) fn sort_label(sort: FileSort, links: bool) -> String {
    match sort {
        FileSort::Name if links => gettext("Address"),
        other => other.label(),
    }
}

impl RoomFilesView {
    pub(in crate::room_files) fn choose(&self, chip: Chip) {
        let imp = self.imp();
        let links = chip == Chip::Links;
        if let Chip::Files(kind) = chip {
            imp.kind.set(kind);
        }
        if imp.showing_links.replace(links) != links {
            imp.split.set_show_sidebar(false);
            imp.detail_event.replace(None);
            imp.detail_link.replace(None);
            imp.grid_toggle.set_sensitive(!links);
            let page = match (links, imp.grid_toggle.is_active()) {
                (true, _) => "links",
                (false, true) => "grid",
                (false, false) => "list",
            };
            imp.view_stack.set_visible_child_name(page);
            self.setup_sort();
        }
        self.refilter();
    }

    pub(in crate::room_files) fn refilter_links(&self, query: String) {
        let imp = self.imp();
        let Some(links) = imp.links.get() else {
            return;
        };
        let empty_query = query.trim().is_empty();
        let shown = links.refilter(imp.sort.get(), self.chosen_sender(), query);
        let detail = imp.detail_link.borrow().clone();
        if !detail.is_some_and(|url| shown.contains(&url)) {
            imp.split.set_show_sidebar(false);
        }
        if !shown.is_empty() {
            imp.content_stack.set_visible_child_name("files");
            return;
        }
        let (title, description) = if links.is_empty() {
            (gettext("No links yet"), String::new())
        } else if empty_query {
            (
                gettext("No matching links"),
                gettext("No links from this person."),
            )
        } else {
            (
                gettext("No matching links"),
                gettext("Try a different search."),
            )
        };
        imp.empty_page.set_icon_name(Some("web-browser-symbolic"));
        imp.empty_page.set_title(&title);
        imp.empty_page.set_description(Some(&description));
        imp.content_stack.set_visible_child_name("empty");
    }
}
