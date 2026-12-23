use adw::prelude::*;
use gettextrs::gettext;

use super::slash::{category_title, grouped_commands, CommandSpec};

pub(crate) fn present(parent: &impl IsA<gtk::Widget>) {
    let page = adw::PreferencesPage::new();
    for (category, specs) in grouped_commands(CommandSpec::is_listed) {
        let group = adw::PreferencesGroup::new();
        group.set_title(&category_title(category));
        for spec in specs {
            let row = adw::ActionRow::builder()
                .title(format!("<tt>{}</tt>", glib::markup_escape_text(spec.usage)))
                .subtitle(glib::markup_escape_text(&gettext(spec.help)))
                .build();
            group.add(&row);
        }
        page.add(&group);
    }

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&page));

    let dialog = adw::Dialog::builder()
        .title(gettext("Slash Commands"))
        .content_width(480)
        .content_height(640)
        .child(&toolbar)
        .build();
    dialog.present(Some(parent));
}
