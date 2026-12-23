use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use super::login::LoginView;

pub(super) const START: &str = "start";
pub(super) const SERVERS: &str = "servers";
pub(super) const FORM: &str = "form";

fn first_page(last_homeserver: &str) -> &'static str {
    if last_homeserver.trim().is_empty() {
        START
    } else {
        FORM
    }
}

impl LoginView {
    pub(super) fn setup_start(&self, last_homeserver: &str) {
        let imp = self.imp();
        for (button, page) in [
            (&imp.have_account_button, FORM),
            (&imp.new_account_button, SERVERS),
            (&imp.servers_back_button, START),
        ] {
            button.connect_clicked(weak!(self as view, move |_| view.show_page(page)));
        }
        imp.form_back_button
            .connect_clicked(weak!(self as view, move |_| {
                let from_servers = view.imp().from_servers.get();
                view.show_page(if from_servers { SERVERS } else { START });
            }));
        for (server, operator) in crate::config::SIGN_UP_HOMESERVERS {
            let row = server_row(server, "go-next-symbolic");
            row.set_subtitle(&gettext("Run by {operator}").replace("{operator}", operator));
            row.connect_activated(weak!(self as view, move |_| view.sign_up_on(server)));
            imp.server_group.add(&row);
        }
        let other = server_row(&gettext("Other Homeserver…"), "go-next-symbolic");
        other.connect_activated(weak!(self as view, move |_| view.show_page(FORM)));
        imp.server_group.add(&other);
        let list = server_row(&gettext("Find a Homeserver"), "adw-external-link-symbolic");
        list.set_subtitle(&gettext(
            "Opens a public list in your browser. Come back and choose Other Homeserver… with the address.",
        ));
        list.connect_activated(|row| {
            crate::support::uri::open_from(row, crate::config::HOMESERVER_LIST_URL);
        });
        imp.server_group.add(&list);
        imp.pages
            .set_visible_child_name(first_page(last_homeserver));
    }

    pub(super) fn show_page(&self, page: &str) {
        let imp = self.imp();
        let left = imp.pages.visible_child_name();
        if left.as_deref() != Some(page) {
            imp.from_servers.set(left.as_deref() == Some(SERVERS));
        }
        imp.pages.set_visible_child_name(page);
    }

    fn sign_up_on(&self, server: &str) {
        self.show_page(FORM);
        self.imp().homeserver_row.set_text(server);
        self.imp().creating.set(true);
        self.start_browser_login();
    }
}

fn server_row(title: &str, icon: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .activatable(true)
        .build();
    row.add_suffix(&gtk::Image::from_icon_name(icon));
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matrix::SignInMethods;

    fn page(view: &LoginView) -> String {
        let name = view.imp().pages.visible_child_name();
        name.expect("a page shows").to_string()
    }

    #[test]
    fn known_homeserver_skips_question() {
        assert_eq!(first_page(""), START);
        assert_eq!(first_page("  "), START);
        assert_eq!(first_page("example.org"), FORM);
    }

    #[test]
    fn choices_open_their_pages() {
        skip_without_gtk!();
        let view = LoginView::default();
        let imp = view.imp();
        view.show_page(START);
        imp.new_account_button.emit_clicked();
        assert_eq!(page(&view), SERVERS);
        imp.servers_back_button.emit_clicked();
        assert_eq!(page(&view), START);
        imp.have_account_button.emit_clicked();
        assert_eq!(page(&view), FORM);
        imp.form_back_button.emit_clicked();
        assert_eq!(page(&view), START);
        view.show_page(SERVERS);
        view.show_page(FORM);
        imp.form_back_button.emit_clicked();
        assert_eq!(page(&view), SERVERS, "back to the list");
        imp.servers_back_button.emit_clicked();
        assert_eq!(page(&view), START);
    }

    #[test]
    fn server_page_links_public_list() {
        skip_without_gtk!();
        let view = LoginView::default();
        let group = view.imp().server_group.get();
        let row = |index| group.row(index).and_downcast::<adw::ActionRow>();
        let offered = u32::try_from(crate::config::SIGN_UP_HOMESERVERS.len()).expect("few");
        let titles: Vec<_> = (offered..offered + 3)
            .filter_map(row)
            .map(|row| row.title())
            .collect();
        assert_eq!(titles, ["Other Homeserver…", "Find a Homeserver"]);
    }

    #[test]
    fn ended_session_opens_form() {
        skip_without_gtk!();
        let view = LoginView::default();
        view.show_page(START);
        view.explain_return(super::super::login::Return::Expired, None, None);
        assert_eq!(page(&view), FORM);
    }

    #[test]
    fn back_hidden_during_sign_in() {
        skip_without_gtk!();
        let view = LoginView::default();
        view.set_busy(true);
        assert!(!view.imp().form_back_button.property::<bool>("visible"));
        view.set_busy(false);
        assert!(view.imp().form_back_button.property::<bool>("visible"));
    }

    // Nothing listens on port 1, so the sign-up stays off the network.
    #[test]
    fn sign_up_can_be_stopped() {
        let _dirs = crate::test_support::isolate_user_dirs();
        skip_without_gtk!();
        crate::settings::LAST_HOMESERVER.set("");
        let view = LoginView::default();
        let window = gtk::Window::builder().child(&view).build();
        window.present();
        crate::test_support::pump();
        view.show_page(SERVERS);
        view.sign_up_on("http://127.0.0.1:1");
        let stop = view.imp().cancel_button.get();
        assert_eq!(page(&view), FORM);
        assert!(stop.is_visible());
        assert_eq!(
            gtk::prelude::GtkWindowExt::focus(&window).as_ref(),
            Some(stop.upcast_ref())
        );
        stop.emit_clicked();
        assert!(crate::test_support::pump_until(|| !view.imp().busy.get()));
        let focus = gtk::prelude::GtkWindowExt::focus(&window).expect("a focus");
        assert!(focus.is_ancestor(&view.imp().homeserver_row.get()));
        assert_eq!(crate::settings::LAST_HOMESERVER.get(), "");
        window.destroy();
    }

    #[test]
    fn failed_sign_up_returns_focus() {
        skip_without_gtk!();
        crate::settings::LAST_HOMESERVER.set("");
        let view = LoginView::default();
        let window = gtk::Window::builder().child(&view).build();
        window.present();
        crate::test_support::pump();
        view.set_busy(true);
        view.imp().cancel_button.set_visible(true);
        view.imp().cancel_button.grab_focus();
        let failed = Err(crate::matrix::SessionError::NoSession);
        view.browser_ended(Some(failed), super::super::login::Way::Create);
        assert!(view.imp().error_label.is_visible());
        let focus = gtk::prelude::GtkWindowExt::focus(&window).expect("a focus");
        assert!(focus.is_ancestor(&view.imp().homeserver_row.get()));
        assert_eq!(crate::settings::LAST_HOMESERVER.get(), "");
        window.destroy();
    }

    #[test]
    fn page_focuses_first_control() {
        skip_without_gtk!();
        let view = LoginView::default();
        let window = gtk::Window::builder().child(&view).build();
        window.present();
        crate::test_support::pump();
        view.show_page(START);
        view.imp().new_account_button.grab_focus();
        view.show_page(SERVERS);
        let focus = gtk::prelude::GtkWindowExt::focus(&window);
        let row = focus.and_downcast::<adw::ActionRow>().expect("a server");
        assert_eq!(row.title(), crate::config::SIGN_UP_HOMESERVERS[0].0);
        window.destroy();
    }

    fn mnemonics(root: &gtk::Widget, found: &mut Vec<gtk::gdk::Key>) {
        if let Some(label) = root.downcast_ref::<gtk::Label>() {
            if label.is_visible() && label.mnemonic_keyval() != gtk::gdk::Key::VoidSymbol {
                found.push(label.mnemonic_keyval());
            }
        }
        let mut child = root.first_child();
        while let Some(widget) = child {
            mnemonics(&widget, found);
            child = widget.next_sibling();
        }
    }

    #[test]
    fn form_mnemonics_are_unique() {
        skip_without_gtk!();
        let view = LoginView::default();
        view.show_page(FORM);
        view.show_methods(SignInMethods {
            register: true,
            ..SignInMethods::UNKNOWN
        });
        let mut found = Vec::new();
        let form = view.imp().pages.visible_child().expect("the form");
        mnemonics(&form, &mut found);
        assert!(found.len() >= 5, "{found:?}");
        let unique: std::collections::HashSet<_> = found.iter().collect();
        assert_eq!(unique.len(), found.len(), "{found:?}");
    }

    #[test]
    #[ignore = "writes PNG files of the sign-in pages into BREVE_FIGURE_DIR"]
    fn render_sign_in_pages() {
        skip_without_gtk!();
        let folder = std::env::var("BREVE_FIGURE_DIR").expect("BREVE_FIGURE_DIR");
        crate::home::figures::load_style();
        let window = crate::window::MatrixClientWindow::new(&crate::test_support::test_app());
        window.show_login();
        window.set_default_size(640, 720);
        let focus = |step: &str| {
            crate::appearance::figures::settle();
            let widget = gtk::prelude::GtkWindowExt::focus(&window);
            let row = widget
                .as_ref()
                .and_then(|w| w.ancestor(adw::PreferencesRow::static_type()));
            eprintln!(
                "focus after {step}: {:?} id {:?} in {:?}",
                widget.as_ref().map(|w| w.type_().name()),
                widget
                    .as_ref()
                    .and_then(gtk::prelude::BuildableExt::buildable_id),
                row.and_downcast::<adw::PreferencesRow>().map(|r| r.title())
            );
        };
        let view = window.login_view();
        let imp = view.imp();
        for (scheme, look) in [
            (adw::ColorScheme::ForceLight, "light"),
            (adw::ColorScheme::ForceDark, "dark"),
        ] {
            adw::StyleManager::default().set_color_scheme(scheme);
            for scale in [1.0, 2.0] {
                crate::appearance::apply_text_scale(scale);
                for name in [START, SERVERS, FORM] {
                    view.show_page(name);
                    let path = format!("{folder}/{look}-{scale}x-{name}.png");
                    crate::appearance::figures::shoot(window.upcast_ref(), &path);
                    focus(&path);
                }
                imp.homeserver_row.set_text("matrix.org");
                view.set_busy(true);
                imp.cancel_button.set_visible(true);
                let path = format!("{folder}/{look}-{scale}x-waiting.png");
                crate::appearance::figures::shoot(window.upcast_ref(), &path);
                focus("busy");
                imp.cancel_button.grab_focus();
                focus("cancel focused");
                imp.cancel_button.set_visible(false);
                view.set_busy(false);
                crate::test_support::pump_for(std::time::Duration::from_millis(500));
                focus("stopped");
                imp.form_back_button.emit_clicked();
                focus("back");
                imp.homeserver_row.set_text("");
            }
        }
        crate::appearance::apply_text_scale(1.0);
        window.destroy();
    }
}
