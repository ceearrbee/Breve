use adw::prelude::*;
use gettextrs::gettext;
use url::Url;

use crate::matrix::{placeholders_in, Tier};

pub(crate) fn open_widget(
    parent: &impl IsA<gtk::Widget>,
    name: &str,
    (template, url): (&str, &Url),
    encrypted: bool,
) {
    let host = url.host_str().unwrap_or_default().to_owned();
    let heading = gettext("Open {}?").replace("{}", name);
    let body = open_body(template, url, encrypted);
    let url = url.clone();
    ask_host(parent, &heading, &body, host, move |parent| {
        launch(parent, &url);
    });
}

#[cfg(feature = "web-embed")]
pub(crate) fn open_here(
    parent: &impl IsA<gtk::Widget>,
    name: &str,
    url: &Url,
    encrypted: bool,
    open: impl Fn(&gtk::Widget) + 'static,
) {
    let host = url.host_str().unwrap_or_default().to_owned();
    let heading = gettext("Open {} Here?").replace("{}", name);
    let mut body = gettext("This widget loads content from {}.").replace("{}", &host);
    if encrypted {
        body.push(' ');
        body.push_str(&gettext(
            "This room is encrypted, but widgets are external and aren't encrypted.",
        ));
    }
    ask_host(parent, &heading, &body, host, open);
}

fn ask_host(
    parent: &impl IsA<gtk::Widget>,
    heading: &str,
    body: &str,
    host: String,
    open: impl Fn(&gtk::Widget) + 'static,
) {
    let (held, heading, body) = (parent.as_ref().clone(), heading.to_owned(), body.to_owned());
    crate::support::parent_prompt::when_allowed(
        parent.as_ref(),
        crate::domain::parental::Limit::Widgets,
        move || ask_allowed_host(&held, &heading, &body, host, open),
    );
}

fn ask_allowed_host(
    parent: &gtk::Widget,
    heading: &str,
    body: &str,
    host: String,
    open: impl Fn(&gtk::Widget) + 'static,
) {
    if crate::settings::widget_host_is_allowed(&host) {
        open(parent);
        return;
    }
    let dialog = crate::support::widgets::alert(
        Some(heading),
        Some(body),
        &[
            ("cancel", &gettext("Cancel")),
            ("open", &gettext("Open")),
            ("always", &gettext("Always Open This Site")),
        ],
    );
    dialog.set_response_appearance("open", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("open"));
    // Weak: after its window closes, the dialog must not keep the panel in memory.
    let parent_weak = parent.downgrade();
    dialog.connect_response(None, move |_, response| {
        if response == "cancel" {
            return;
        }
        if response == "always" {
            crate::settings::allow_widget_host(&host);
        }
        let Some(parent) = parent_weak.upgrade() else {
            return;
        };
        open(&parent);
    });
    dialog.present(Some(parent));
}

fn launch(parent: &impl IsA<gtk::Widget>, url: &Url) {
    tracing::debug!("opening widget in browser");
    crate::support::uri::open_from(parent, url.as_str());
}

fn open_body(template: &str, url: &Url, encrypted: bool) -> String {
    consent_body(url.host_str().unwrap_or_default(), template, encrypted)
}

fn consent_body(host: &str, url: &str, encrypted: bool) -> String {
    let mut body = gettext("This opens {} in your browser.").replace("{}", host);
    let personal: Vec<&str> = placeholders_in(url)
        .into_iter()
        .filter(|p| p.tier == Tier::Personal)
        .map(|p| p.label)
        .collect();
    if !personal.is_empty() {
        body.push(' ');
        body.push_str(
            &gettext("This widget asks for {}, which Breve won't share.")
                .replace("{}", &join_labels(&personal)),
        );
    }
    if encrypted {
        body.push(' ');
        body.push_str(&gettext(
            "This room is encrypted, but widgets are external and aren't encrypted.",
        ));
    }
    body
}

fn join_labels(labels: &[&str]) -> String {
    match labels {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [head @ .., last] => format!("{} {} {last}", head.join(", "), gettext("and")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notice_reads_url_before_fill() {
        let template = "https://board.example.org/?user=$matrix_user_id";
        let filled = Url::parse("https://board.example.org/?user=").expect("an address");
        assert!(open_body(template, &filled, false).contains("won't share"));
    }

    #[test]
    fn plain_widget_gets_plain_text() {
        let body = consent_body("call.example.org", "https://call.example.org/room", false);
        assert_eq!(body, "This opens call.example.org in your browser.");
    }

    #[test]
    fn copy_names_personal_placeholders() {
        let url =
            "https://w.example.org/?u=$matrix_user_id&n=$matrix_display_name&r=$matrix_room_id";
        let body = consent_body("w.example.org", url, false);
        assert!(body.contains("your display name"));
        assert!(body.contains("your Matrix user id"));
        assert!(body.contains("won't share"));
        // A room placeholder isn't personal and isn't named.
        assert!(!body.contains("the id of this room"));
    }

    #[test]
    fn encrypted_room_adds_one_sentence() {
        let body = consent_body("w.example.org", "https://w.example.org/", true);
        assert!(body.contains("This room is encrypted"));
    }

    #[test]
    fn labels_join_in_readable_list() {
        assert_eq!(join_labels(&["a"]), "a");
        assert_eq!(join_labels(&["a", "b"]), "a and b");
        assert_eq!(join_labels(&["a", "b", "c"]), "a, b and c");
    }
}
