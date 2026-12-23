//! Renders of the Parental Controls mockup, light and dark, into `BREVE_FIGURE_DIR`.

use adw::prelude::*;
use gettextrs::gettext;

use super::parental_page::Lock;
use super::parental_rows::{allow_entry_row, allow_rows, group, resting_page};
use super::Preferences;
use crate::domain::parental::Settings;
use crate::support::parent_lock;

const WIDTH: i32 = 960;
const HEIGHT: i32 = 720;

// The tab reads the lock itself on each refresh, so the lock is set for real.
fn window(lock: Lock) -> Preferences {
    parent_lock::lock();
    parent_lock::hold((lock != Lock::Unset).then(|| Settings {
        allow: Some(vec!["@alice:example.org".into(), "example.org".into()]),
        ..Default::default()
    }));
    if lock == Lock::Unlocked {
        let unlocked =
            glib::MainContext::default().block_on(parent_lock::unlock("test".to_owned()));
        assert!(unlocked.is_ok(), "the password of `hold`");
    }
    let prefs = Preferences::default();
    prefs.set_default_size(WIDTH, HEIGHT);
    prefs.show_parental(lock);
    prefs
}

fn draw(prefs: &impl IsA<gtk::Window>, height: i32, path: &str) {
    draw_at(prefs, WIDTH, height, path);
}

fn draw_at(window: &impl IsA<gtk::Window>, width: i32, height: i32, path: &str) {
    window.set_default_size(width, height);
    let Some((node, _, _)) =
        crate::manual::figures::widget_node(window.as_ref().upcast_ref::<gtk::Widget>(), 1.0)
    else {
        panic!("{path}: the window drew nothing");
    };
    let renderer = gtk::gsk::CairoRenderer::new();
    renderer.realize(None).expect("an off-screen renderer");
    renderer
        .render_texture(&node, None)
        .save_to_png(path)
        .expect("the picture is written");
    renderer.unrealize();
}

fn advanced() -> adw::PreferencesGroup {
    let (allow, _) = allow_rows();
    allow.set_enable_expansion(true);
    for entry in ["@alice:example.org", "example.org"] {
        allow.add_row(&allow_entry_row(entry).0);
    }
    group(&gettext("Allowed Invites"), &[allow.upcast_ref()])
}

fn unlock_dialog(prefs: &Preferences) {
    let dialog = crate::support::password_dialog::password_dialog(
        &gettext("Unlock Parental Controls"),
        &gettext("Enter the parent password."),
        &gettext("Unlock"),
        adw::ResponseAppearance::Suggested,
        |_| {},
    );
    dialog.present(Some(prefs));
}

#[test]
#[ignore = "writes PNG files"]
fn render_parental_mockups() {
    skip_without_gtk!();
    let directory = std::env::var("BREVE_FIGURE_DIR").unwrap_or_else(|_| ".".to_owned());
    let display = gtk::gdk::Display::default().expect("a display");
    gtk::IconTheme::for_display(&display).add_resource_path("/io/github/ceearrbee/Breve/icons");
    crate::home::figures::load_style();
    crate::settings::MOTION_ENABLED.set(false);
    let walks: Vec<String> = crate::onboarding::walks::ALL_WALKS
        .iter()
        .map(|walk| walk.as_key().to_owned())
        .collect();
    crate::settings::ONBOARDING_WALKS_SEEN.set(&walks);
    let manager = adw::StyleManager::default();
    for (scheme, suffix) in [
        (adw::ColorScheme::ForceLight, ""),
        (adw::ColorScheme::ForceDark, "-dark"),
    ] {
        manager.set_color_scheme(scheme);
        crate::appearance::apply();
        let at = |name: &str| format!("{directory}/{name}{suffix}.png");
        draw(&window(Lock::Unset), HEIGHT, &at("2-set-password"));
        draw(&window(Lock::Locked), HEIGHT, &at("3-locked"));
        let prefs = window(Lock::Locked);
        unlock_dialog(&prefs);
        draw(&prefs, HEIGHT, &at("4-unlock"));
        draw(&window(Lock::Unlocked), HEIGHT, &at("5-unlocked"));
        draw(&window(Lock::Unlocked), 2700, &at("5-unlocked-full"));
        draw_at(&window(Lock::Unlocked), 360, 2700, &at("5-unlocked-narrow"));
        for (width, name) in [(960, "10-buddy-list"), (360, "10-buddy-list-narrow")] {
            let prefs = window(Lock::Locked);
            prefs.show_page("buddy-list");
            draw_at(&prefs, width, 1700, &at(name));
        }
        let advanced = adw::Clamp::builder()
            .maximum_size(560)
            .child(&advanced())
            .margin_top(24)
            .margin_bottom(24)
            .build();
        let holder = adw::Window::builder().content(&advanced).build();
        draw_at(&holder, 640, 420, &at("6-advanced"));
        let resting = adw::ToolbarView::new();
        resting.add_top_bar(&adw::HeaderBar::new());
        resting.set_content(Some(&resting_page(7)));
        let window = adw::Window::builder().content(&resting).build();
        draw_at(&window, 400, HEIGHT, &at("9-resting"));
    }
    parent_lock::hold(None);
}
