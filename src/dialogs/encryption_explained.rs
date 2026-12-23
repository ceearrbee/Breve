use adw::prelude::*;
use gettextrs::gettext;

use crate::domain::trust_text::{learn_more, Topic};
use crate::onboarding::examples;

const ACTION: &str = "app.explain-encryption";

pub(crate) fn learn_button(topic: Topic) -> gtk::Button {
    let button = gtk::Button::builder()
        .label(learn_more())
        .valign(gtk::Align::Center)
        .css_classes(["flat", "caption"])
        .build();
    aim(&button, topic);
    button
}

pub(crate) fn aim(button: &gtk::Button, topic: Topic) {
    button.set_action_name(Some(ACTION));
    button.set_action_target_value(Some(&topic.key().to_variant()));
}

pub(crate) fn present(parent: &impl IsA<gtk::Widget>, topic: Topic) {
    build(topic).0.present(Some(parent));
}

fn build(topic: Topic) -> (adw::Dialog, adw::Carousel) {
    let carousel = adw::Carousel::builder()
        .hexpand(true)
        .vexpand(true)
        .allow_scroll_wheel(false)
        .build();
    for topic in Topic::ALL {
        carousel.append(&page(topic));
    }
    let bar = gtk::CenterBox::builder()
        .margin_top(6)
        .margin_bottom(6)
        .margin_start(6)
        .margin_end(6)
        .build();
    let back = step_button(&carousel, "go-previous-symbolic", &gettext("Previous"), -1);
    let next = step_button(&carousel, "go-next-symbolic", &gettext("Next"), 1);
    let dots = adw::CarouselIndicatorDots::builder()
        .carousel(&carousel)
        .build();
    bar.set_start_widget(Some(&back));
    bar.set_center_widget(Some(&dots));
    bar.set_end_widget(Some(&next));

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&carousel));
    toolbar.add_bottom_bar(&bar);

    // A carousel has no positions to scroll to before its first layout.
    crate::support::laid_out::when_laid_out(
        &carousel,
        crate::support::laid_out::has_size,
        move |carousel| carousel.scroll_to(&carousel.nth_page(topic.index()), false),
    );
    let dialog = adw::Dialog::builder()
        .title(gettext("Encryption Explained"))
        .content_width(480)
        .content_height(520)
        .child(&toolbar)
        .build();
    (dialog, carousel)
}

fn step_button(carousel: &adw::Carousel, icon: &str, name: &str, by: i32) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.add_css_class("flat");
    crate::support::widgets::name_control(&button, name);
    let sync = move |button: &gtk::Button, carousel: &adw::Carousel| {
        button.set_sensitive(neighbor(carousel.position(), carousel.n_pages(), by).is_some());
    };
    sync(&button, carousel);
    carousel.connect_position_notify(weak!(button, move |carousel| sync(&button, carousel)));
    button.connect_clicked(weak!(carousel, move |_| {
        if let Some(to) = neighbor(carousel.position(), carousel.n_pages(), by) {
            carousel.scroll_to(&carousel.nth_page(to), crate::appearance::motion_allowed());
        }
    }));
    button
}

fn neighbor(position: f64, pages: u32, by: i32) -> Option<u32> {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let at = position.round().max(0.0) as u32;
    at.checked_add_signed(by).filter(|to| *to < pages)
}

fn page(topic: Topic) -> gtk::Widget {
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .valign(gtk::Align::Center)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(18)
        .margin_end(18)
        .build();
    column.append(&match topic {
        Topic::Rooms => examples::encryption(),
        Topic::People => examples::verified_contact(),
        Topic::Devices => examples::trusted_devices(),
        Topic::RecoveryKey => examples::recovery_key(),
        Topic::Warnings => examples::trust_warning(),
    });
    let title = gtk::Label::builder()
        .label(topic.title())
        .wrap(true)
        .justify(gtk::Justification::Center)
        .accessible_role(gtk::AccessibleRole::Heading)
        .css_classes(["title-2"])
        .build();
    column.append(&title);
    column.append(
        &gtk::Label::builder()
            .label(topic.body())
            .wrap(true)
            .max_width_chars(48)
            .justify(gtk::Justification::Center)
            .build(),
    );
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .hexpand(true)
        .child(&column)
        .build()
        .upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbor_stops_at_ends() {
        assert_eq!(neighbor(0.0, 5, -1), None);
        assert_eq!(neighbor(0.0, 5, 1), Some(1));
        assert_eq!(neighbor(3.6, 5, 1), None);
        assert_eq!(neighbor(4.0, 5, -1), Some(3));
        assert_eq!(neighbor(0.0, 0, 1), None);
    }

    #[test]
    fn dialog_opens_at_topic() {
        skip_without_gtk!();
        let window = adw::Window::builder()
            .default_width(700)
            .default_height(700)
            .build();
        window.present();
        let (dialog, carousel) = build(Topic::Devices);
        dialog.present(Some(&window));
        assert_eq!(carousel.n_pages(), 5);
        assert!(
            crate::test_support::pump_until(|| (carousel.position() - 2.0).abs() < 0.01),
            "at {}",
            carousel.position()
        );
        window.destroy();
    }

    #[test]
    fn learn_button_names_topic() {
        skip_without_gtk!();
        let button = learn_button(Topic::Warnings);
        assert_eq!(button.action_name().as_deref(), Some(ACTION));
        assert_eq!(
            button.action_target_value().and_then(|v| v.get::<String>()),
            Some("warnings".to_owned())
        );
    }

    #[test]
    #[ignore = "writes PNG files; run it to see each page"]
    fn render_encryption_explained() {
        skip_without_gtk!();
        crate::home::figures::load_style();
        let directory = std::env::var("BREVE_FIGURE_DIR").unwrap_or_else(|_| ".".to_owned());
        for topic in Topic::ALL {
            let window = gtk::Window::builder()
                .default_width(480)
                .default_height(520)
                .child(&page(topic))
                .build();
            crate::appearance::figures::shoot(
                window.upcast_ref(),
                &format!("{directory}/explain-{}.png", topic.key()),
            );
            window.destroy();
        }
    }
}
