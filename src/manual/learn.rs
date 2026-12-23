use adw::prelude::*;
use gettextrs::gettext;

use crate::onboarding::catalog;
use crate::onboarding::walks::ALL_WALKS;

pub(super) const ID: &str = "learn";

pub(super) fn title() -> String {
    gettext("Learn Breve")
}

pub(super) fn search_words() -> String {
    let mut words = vec![
        title(),
        gettext("Setup and overview"),
        gettext("Run Setup Again"),
        gettext("Feature Guide"),
        gettext("Guided Tour"),
        gettext("Encryption Explained"),
        gettext("Walkthroughs"),
        gettext("The buddy list"),
        gettext("Tips and first steps"),
        gettext("Show the tips again"),
        gettext("Show the first steps again"),
    ];
    words.extend(ALL_WALKS.iter().map(|id| catalog::walk_title(*id)));
    words.join("\n")
}

pub(super) fn page() -> gtk::Widget {
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(24)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(12)
        .margin_end(12)
        .build();
    column.append(&tour_group());
    column.append(&walks_group());
    column.append(&again_group());
    adw::Clamp::builder()
        .maximum_size(super::view::MEASURE)
        .child(&column)
        .build()
        .upcast()
}

fn tour_group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Setup and overview"))
        .build();
    group.add(&action_row(
        &gettext("Run Setup Again"),
        &gettext("Select your wording, window layout, and message style again."),
        &gettext("Start"),
        "app.welcome-setup",
        None,
    ));
    let guide = row(
        &gettext("Feature Guide"),
        &gettext("Browse every part of Breve by chapter with interactive examples."),
    );
    let open = suffix(&guide, &gettext("Open"));
    open.connect_clicked(|button| {
        if let Some(root) = button.root() {
            crate::onboarding::present_tour(&root);
        }
    });
    group.add(&guide);
    group.add(&action_row(
        &gettext("Guided Tour"),
        &gettext("Walk through the buddy list, Home, and an open conversation with pointers."),
        &gettext("Start"),
        "app.guided-tour",
        Some("full"),
    ));
    group.add(&action_row(
        &gettext("Encryption Explained"),
        &gettext("What encryption, verification, and the warnings mean for you."),
        &gettext("Open"),
        "app.explain-encryption",
        Some("rooms"),
    ));
    group
}

fn walks_group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Walkthroughs"))
        .description(gettext(
            "Short interactive pointers for individual windows and panels.",
        ))
        .build();
    let start = gettext("Start");
    group.add(&action_row(
        &gettext("The buddy list"),
        &gettext("The center of Breve, where you reach your spaces, rooms, and direct messages."),
        &start,
        "app.guided-tour",
        Some("quick"),
    ));
    for id in ALL_WALKS {
        group.add(&action_row(
            &catalog::walk_title(id),
            catalog::walk_summary(id).trim_end_matches('.'),
            &start,
            "app.show-around",
            Some(id.as_key()),
        ));
    }
    group
}

fn again_group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Tips and first steps"))
        .build();
    let tips = row(
        &gettext("Show the tips again"),
        &gettext("Tips and walkthrough prompts appear the first time you use a feature"),
    );
    suffix(&tips, &gettext("Reset")).connect_clicked(|button| {
        crate::onboarding::tips::reset();
        crate::support::widgets::toast_near(
            button,
            &gettext("Tips and walkthroughs will show again the next time you use each feature."),
        );
    });
    group.add(&tips);
    let steps = row(
        &gettext("Show the first steps again"),
        &gettext("A quick setup checklist that updates as you complete each step"),
    );
    suffix(&steps, &gettext("Show")).connect_clicked(|button| {
        let words = if crate::onboarding::checklist_card::reopen() {
            gettext("First steps are shown on Home or above the buddy list.")
        } else {
            gettext("All first steps are complete.")
        };
        crate::support::widgets::toast_near(button, &words);
    });
    group.add(&steps);
    group
}

fn row(title: &str, subtitle: &str) -> adw::ActionRow {
    adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .build()
}

fn suffix(row: &adw::ActionRow, label: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .label(label)
        .valign(gtk::Align::Center)
        .build();
    button.add_css_class("flat");
    button.update_property(&[gtk::accessible::Property::Label(&format!(
        "{label}: {}",
        row.title()
    ))]);
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));
    button
}

fn action_row(
    title: &str,
    subtitle: &str,
    label: &str,
    action: &str,
    target: Option<&str>,
) -> adw::ActionRow {
    let row = row(title, subtitle);
    let button = suffix(&row, label);
    button.set_action_name(Some(action));
    button.set_action_target_value(target.map(ToVariant::to_variant).as_ref());
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_offers_every_walk() {
        skip_without_gtk!();
        let page = page();
        let mut targets = Vec::new();
        collect_targets(&page, &mut targets);
        for id in ALL_WALKS {
            assert!(
                targets.contains(&format!("app.show-around:{}", id.as_key())),
                "no row for {id:?}"
            );
        }
        assert!(targets.contains(&"app.guided-tour:quick".to_owned()));
        assert!(targets.contains(&"app.guided-tour:full".to_owned()));
        assert!(targets.contains(&"app.explain-encryption:rooms".to_owned()));
    }

    #[test]
    #[ignore = "writes PNG files; run it to see Learn Breve and the Security page"]
    fn render_learn_breve_and_security() {
        skip_without_gtk!();
        crate::home::figures::load_style();
        let directory = std::env::var("BREVE_FIGURE_DIR").unwrap_or_else(|_| ".".to_owned());
        let help = super::super::view::build();
        help.set_default_size(1000, 760);
        super::super::view::show(&help, ID);
        crate::appearance::figures::shoot(
            help.upcast_ref(),
            &format!("{directory}/learn-breve.png"),
        );
        help.destroy();
        let account = crate::preferences::Preferences::default();
        // Notification settings panic in the SDK for a client with no user ID.
        let (_server, client) =
            glib::MainContext::new().block_on(crate::test_support::on_runtime(async {
                let (server, client) = crate::test_support::mock_client().await;
                (server, client)
            }));
        account.set_client(client);
        account.set_default_size(1000, 900);
        account.show_page("account");
        crate::appearance::figures::shoot(
            account.upcast_ref(),
            &format!("{directory}/account-profile.png"),
        );
        account.show_page("encryption");
        crate::appearance::figures::shoot(
            account.upcast_ref(),
            &format!("{directory}/account-security.png"),
        );
        account.destroy();
    }

    fn collect_targets(widget: &gtk::Widget, out: &mut Vec<String>) {
        if let Some(button) = widget.downcast_ref::<gtk::Button>() {
            if let (Some(action), Some(target)) =
                (button.action_name(), button.action_target_value())
            {
                out.push(format!("{action}:{}", target.str().unwrap_or_default()));
            }
        }
        let mut child = widget.first_child();
        while let Some(current) = child {
            collect_targets(&current, out);
            child = current.next_sibling();
        }
    }
}
