use adw::prelude::*;
use gettextrs::gettext;
use matrix_sdk::ruma::UserId;

pub(crate) fn present_own(parent: &impl IsA<gtk::Widget>, user_id: &UserId) {
    present(
        parent,
        &gettext("Link to You"),
        &user_id.matrix_to_uri().to_string(),
    );
}

pub(crate) fn own_button(client: &matrix_sdk::Client) -> gtk::Button {
    let button = gtk::Button::builder()
        .label(gettext("Share Your Link"))
        .halign(gtk::Align::Center)
        .css_classes(["pill"])
        .visible(false)
        .build();
    let user_id = client.user_id().map(ToOwned::to_owned);
    button.connect_clicked(move |button| {
        if let Some(user_id) = &user_id {
            present_own(button, user_id);
        }
    });
    button
}

pub(crate) fn present(parent: &impl IsA<gtk::Widget>, title: &str, link: &str) {
    let dialog = build(title, link);
    dialog.present(Some(parent));
}

fn build(title: &str, link: &str) -> adw::Dialog {
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&content(link)));
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&view));
    adw::Dialog::builder()
        .title(title)
        .content_width(360)
        .child(&toasts)
        .build()
}

fn content(link: &str) -> gtk::Box {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();
    if let Some((width, modules)) = super::qr_code::modules_of(link) {
        let picture = gtk::Picture::for_paintable(&super::qr_code::texture(width, &modules));
        picture.set_can_shrink(true);
        picture.set_size_request(240, 240);
        picture.set_alternative_text(Some(&gettext("QR code for the link")));
        content.append(&picture);
    }
    let label = gtk::Label::builder()
        .label(link)
        .selectable(true)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::Char)
        .justify(gtk::Justification::Center)
        .build();
    content.append(&label);
    let copy = gtk::Button::builder()
        .label(gettext("Copy Link"))
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();
    let text = link.to_owned();
    copy.connect_clicked(move |button| {
        button.clipboard().set_text(&text);
        crate::support::widgets::toast_near(button, &gettext("Link copied"));
    });
    content.append(&copy);
    content
}

#[cfg(test)]
mod tests {
    use adw::prelude::*;

    #[test]
    fn dialog_can_show_a_toast() {
        skip_without_gtk!();
        let dialog = super::build("Link", "https://matrix.to/#/@alice:example.org");
        assert!(crate::support::widgets::toast_overlay_near(&dialog).is_some());
    }

    #[test]
    fn dialog_holds_code_and_link() {
        skip_without_gtk!();
        let content = super::content("https://matrix.to/#/@alice:example.org");
        let mut pictures = 0;
        let mut labels = Vec::new();
        let mut stack = vec![content.upcast::<gtk::Widget>()];
        while let Some(widget) = stack.pop() {
            if widget.is::<gtk::Picture>() {
                pictures += 1;
            }
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                labels.push(label.label().to_string());
            }
            let mut child = widget.first_child();
            while let Some(next) = child {
                child = next.next_sibling();
                stack.push(next);
            }
        }
        assert_eq!(pictures, 1);
        assert!(labels
            .iter()
            .any(|text| text.contains("@alice:example.org")));
    }
}
