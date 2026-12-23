use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use super::OnboardingSetup;

impl OnboardingSetup {
    pub(super) fn welcome_page(&self) -> gtk::Widget {
        let start = gtk::Button::builder()
            .label(gettext("Start Setup"))
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        start.connect_clicked(weak!(self as setup, move |_| setup.start()));
        let skip = gtk::Button::builder()
            .label(gettext("Skip Setup"))
            .halign(gtk::Align::Center)
            .css_classes(["pill"])
            .build();
        skip.connect_clicked(weak!(self as setup, move |_| {
            setup.close();
        }));
        let buttons = gtk::Box::new(gtk::Orientation::Vertical, 12);
        buttons.append(&start);
        buttons.append(&skip);
        let user_id = self.imp().user_id.borrow().clone();
        let page = adw::StatusPage::builder()
            .icon_name(crate::config::APP_ID)
            .title(gettext("Welcome to Breve"))
            .description(signed_in_text(None, &user_id))
            .child(&buttons)
            .build();
        if let Some(client) = self.imp().client.borrow().clone() {
            crate::support::widgets::on_tokio_ok(
                &page,
                async move { crate::matrix::account_name(&client).await },
                move |page, name| {
                    let name = name.unwrap_or_default();
                    page.set_description(Some(&signed_in_text(name.as_deref(), &user_id)));
                },
            );
        }
        page.upcast()
    }
}

// Pango markup. A name that only repeats the user ID's first part is left out.
fn signed_in_text(name: Option<&str>, user_id: &str) -> String {
    let localpart = user_id
        .strip_prefix('@')
        .and_then(|id| id.split(':').next());
    let name = crate::matrix::shown_name(name).filter(|name| Some(name.as_str()) != localpart);
    let address = glib::markup_escape_text(user_id);
    match name {
        Some(name) => crate::support::i18n::fill(
            &gettext("You are signed in as {name} ({address})."),
            &[
                ("{name}", &glib::markup_escape_text(&name)),
                ("{address}", &address),
            ],
        ),
        None => crate::support::i18n::fill(
            &gettext("You are signed in as {address}."),
            &[("{address}", &address)],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::signed_in_text;

    #[test]
    fn name_comes_before_user_id() {
        assert_eq!(
            signed_in_text(Some("Alice"), "@alice:example.org"),
            "You are signed in as Alice (@alice:example.org)."
        );
    }

    #[test]
    fn missing_name_leaves_user_id() {
        for name in [None, Some(""), Some("alice")] {
            assert_eq!(
                signed_in_text(name, "@alice:example.org"),
                "You are signed in as @alice:example.org."
            );
        }
    }

    #[test]
    fn markup_in_name_is_escaped() {
        assert_eq!(
            signed_in_text(Some("<b>Alice & Co"), "@alice:example.org"),
            "You are signed in as &lt;b&gt;Alice &amp; Co (@alice:example.org)."
        );
    }
}
