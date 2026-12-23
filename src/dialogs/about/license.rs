use adw::prelude::*;
use gettextrs::gettext;

use super::{boxed_list, column, group, link_out, paragraph, scrolled};

const LICENSE_URL: &str = "https://www.gnu.org/licenses/agpl-3.0.html";
const CREDITS_FILE: &str = "THIRD-PARTY-NOTICES";

fn credits_url() -> String {
    format!("{}/blob/main/{CREDITS_FILE}", crate::config::REPOSITORY)
}

pub(super) fn page() -> gtk::ScrolledWindow {
    let column = column();
    column.append(&license());
    column.append(&credits());
    column.append(&source());
    scrolled(&column)
}

fn license() -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("card");
    card.add_css_class("about-news");
    card.append(&paragraph(
        &gettext(
            "Breve is free software. You can share it and change it under the terms \
             of the GNU Affero General Public License, version 3 or later.",
        ),
        "about-lead",
    ));
    card.append(&paragraph(
        &gettext(
            "Breve comes with no warranty, including the implied warranties of \
             merchantability and fitness for a particular purpose. See the license \
             for details.",
        ),
        "dimmed",
    ));
    card.append(&paragraph(
        &gettext(
            "If you run a modified copy of Breve for other people over a network, \
             you must also offer them its source code.",
        ),
        "dimmed",
    ));
    card
}

fn credits() -> adw::PreferencesGroup {
    let block = group(&gettext("Credits"));
    block.set_description(Some(&gettext(
        "Breve is made by its contributors and built on many other free software \
         projects.",
    )));
    let list = boxed_list();
    list.append(&link_out(
        &gettext("Contributors and Credits"),
        &gettext(
            "The people who made Breve, and the projects, fonts and icon sets it uses, with their licenses",
        ),
        credits_url(),
    ));
    block.add(&list);
    block
}

fn source() -> adw::PreferencesGroup {
    let block = group(&gettext("Copyright © 2026 the Breve contributors"));
    block.set_description(Some(&gettext(
        "Each source file names its license. Code from other projects keeps its own license.",
    )));
    let list = boxed_list();
    list.append(&link_out(
        &gettext("Read the License"),
        &gettext("GNU Affero General Public License, version 3"),
        LICENSE_URL.to_owned(),
    ));
    list.append(&link_out(
        &gettext("Source Code"),
        &gettext("The Breve repository"),
        crate::config::REPOSITORY.to_owned(),
    ));
    block.add(&list);
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_link_names_tracked_file() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(root.join(CREDITS_FILE).is_file());
        assert!(credits_url().ends_with(&format!("/blob/main/{CREDITS_FILE}")));
    }
}
