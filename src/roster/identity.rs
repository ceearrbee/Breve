use gettextrs::gettext;

use super::*;

// `(stored value, English label, orb CSS class)`. Hidden publishes `offline`, sends no typing
// notice and only private read receipts (`settings::activity`).
const PRESENCE_OPTIONS: [(&str, &str, &str); 3] = [
    ("online", crate::support::i18n::N_("Available"), "online"),
    ("away", crate::support::i18n::N_("Away"), "away"),
    (
        crate::settings::HIDDEN_PRESENCE,
        crate::support::i18n::N_("Hidden"),
        "offline",
    ),
];

pub(super) const NO_STATUS_EMOJI: &str = "🙂";

impl RosterView {
    /// A large avatar would widen the narrow minimum width.
    pub(super) fn size_identity_avatar(&self) {
        let choice = if self.collapse() == crate::domain::layout::Collapse::List {
            crate::settings::AVATAR_SIZE_KEY.get()
        } else {
            crate::settings::AvatarSize::Small
        };
        self.imp()
            .identity_avatar
            .set_size(crate::appearance::avatar_sizes(choice).identity);
    }

    pub(super) fn setup_self_card(&self) {
        let imp = self.imp();
        self.size_identity_avatar();
        crate::support::widgets::settings_listener_for(
            self,
            "identity picture",
            crate::settings::AVATAR_SIZE_KEYS,
            weak!(self as roster, move |_| roster.size_identity_avatar()),
        );
        crate::application::listen(
            self,
            crate::application::Signal::InterfaceScale,
            weak!(self as roster, move || roster.size_identity_avatar()),
        );

        let entry = imp.personal_message.get();
        entry.set_text(&crate::settings::PERSONAL_MESSAGE.get());
        entry.connect_activate(weak!(self as view, move |_| view.publish_status()));
        let leave = gtk::EventControllerFocus::new();
        // Focus can leave while a parent's one allowed action runs, so only Enter asks then.
        leave.connect_leave(weak!(self as view, move |_| {
            use crate::support::parent_lock::{blocks, is_unlocked};
            if !blocks(crate::domain::parental::Limit::Profile) || is_unlocked() {
                view.publish_status();
            }
        }));
        entry.add_controller(leave);

        // `EmojiChooser` is heavy, so build it on the first click.
        imp.status_emoji_button
            .set_create_popup_func(weak!(self as view, move |button| {
                if button.popover().is_some() {
                    return;
                }
                let chooser = gtk::EmojiChooser::new();
                chooser.connect_emoji_picked(glib::clone!(
                    #[weak]
                    view,
                    move |_, emoji| {
                        view.imp().status_emoji_button.set_label(emoji);
                        view.publish_status();
                    }
                ));
                button.set_popover(Some(&chooser));
            }));

        self.install_presence_menu();
    }

    // The stored value is sent as the presence on every later sync request.
    fn install_presence_menu(&self) {
        let action = gtk::gio::SimpleAction::new_stateful(
            "presence",
            Some(glib::VariantTy::STRING),
            &crate::settings::PRESENCE.get().to_variant(),
        );
        action.connect_activate(weak!(self as view, move |action, target| {
            let Some(value) = target.and_then(glib::Variant::get::<String>) else {
                return;
            };
            action.set_state(&value.to_variant());
            crate::settings::PRESENCE.set(&value);
            view.apply_presence(&value);
            view.publish_presence(&value);
        }));
        let group = gtk::gio::SimpleActionGroup::new();
        group.add_action(&action);
        crate::support::advanced::follow(self, move |view| {
            let choice = crate::settings::PRESENCE.get();
            let shown = crate::settings::shown_presence(&choice);
            action.set_state(&shown.to_variant());
            action.set_enabled(!crate::support::parent_lock::blocks(
                crate::domain::parental::Limit::StayHidden,
            ));
            view.apply_presence(shown);
        });
        self.insert_action_group("header", Some(&group));
        let states = gtk::gio::Menu::new();
        for (value, label, _) in PRESENCE_OPTIONS {
            let item = gtk::gio::MenuItem::new(Some(&gettext(label)), None);
            item.set_action_and_target_value(Some("header.presence"), Some(&value.to_variant()));
            states.append_item(&item);
        }
        let menu = gtk::gio::Menu::new();
        menu.append_section(None, &states);
        let imp = self.imp();
        let section = |model: &gtk::gio::MenuModel, index| {
            model.item_link(index, gtk::gio::MENU_LINK_SECTION)
        };
        let strip = gtk::gio::Menu::new();
        strip.append_section(None, &states);
        if let Some(account) = section(&imp.identity_menu, 0) {
            menu.append_section(None, &account);
            strip.append_section(None, &account);
        }
        imp.presence_button.set_menu_model(Some(&menu));
        if let Some(read) = section(&imp.sort_menu, 1) {
            strip.append_section(None, &read);
        }
        imp.icon_strip_identity_button.set_menu_model(Some(&strip));
    }

    fn apply_presence(&self, value: &str) {
        let imp = self.imp();
        let (label, orb) = PRESENCE_OPTIONS
            .iter()
            .find(|(v, _, _)| *v == value)
            .map_or(("Available", "online"), |(_, l, o)| (*l, *o));
        let label = gettext(label);
        imp.presence_label.set_label(&label);
        imp.presence_button
            .update_property(&[gtk::accessible::Property::Label(
                &gettext("State: {state}").replace("{state}", &label),
            )]);
        imp.presence_orb
            .set_css_classes(&["presence", "self-orb", orb]);
    }

    fn publish_presence(&self, value: &str) {
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        let value = value.to_owned();
        glib::spawn_future_local(async move {
            crate::support::runtime::spawn_tokio(async move {
                crate::matrix::publish_presence(&client, &value).await;
            })
            .await
            .unwrap_or_default();
        });
    }

    // Removes the profile field if both are empty.
    fn publish_status(&self) {
        let imp = self.imp();
        let text = imp.personal_message.text().to_string();
        let emoji = imp.status_emoji_button.label().map_or_else(
            || NO_STATUS_EMOJI.to_owned(),
            |label| label.as_str().to_owned(),
        );
        let Some(status) = status_to_publish(&emoji, &text, imp.published_status.borrow().as_ref())
        else {
            crate::settings::PERSONAL_MESSAGE.set(&text);
            return;
        };
        let limit = crate::domain::parental::Limit::Profile;
        if left_empty(&status, imp.published_status.borrow().as_ref())
            && crate::support::parent_lock::blocks(limit)
        {
            return;
        }
        let again = weak!(self as view, move || view.publish_status());
        if crate::support::parent_prompt::refuses(Some(self.upcast_ref()), limit, again) {
            return;
        }
        crate::settings::PERSONAL_MESSAGE.set(&text);
        let Some(client) = imp.client.borrow().clone() else {
            return;
        };
        let sent = status.clone();
        // A write for the previous account must not mark a status for the next one.
        let generation = crate::matrix::current_session_generation();
        crate::support::widgets::on_tokio_ok(
            self,
            async move { crate::matrix::set_status(&client, &status.0, &status.1).await },
            move |view, outcome| match outcome {
                _ if !crate::matrix::session_is(generation) => {}
                Ok(()) => {
                    view.imp().published_status.replace(Some(sent));
                }
                Err(error) => {
                    // The entry keeps the typed text, so a silent failure would look like a
                    // published status.
                    tracing::warn!(%error, "failed to publish status");
                    crate::support::widgets::toast_near(
                        view,
                        &gettext("Couldn't publish the status"),
                    );
                }
            },
        );
    }

    /// The next account must not show or publish the old name, avatars or status line.
    pub(super) fn reset_identity(&self) {
        let imp = self.imp();
        imp.identity_name.set_label("");
        for avatar in [&imp.identity_avatar, &imp.icon_strip_identity_avatar] {
            avatar.set_text(None);
            avatar.set_custom_image(None::<&gdk::Paintable>);
        }
        imp.personal_message.set_text("");
        imp.status_emoji_button.set_label(NO_STATUS_EMOJI);
        imp.published_status.replace(None);
        crate::settings::PERSONAL_MESSAGE.set("");
        crate::onboarding::checklist_card::forget_account_has_avatar();
    }

    fn load_published_status(&self, client: &Client) {
        let client = client.clone();
        let generation = crate::matrix::current_session_generation();
        crate::support::widgets::on_tokio_ok(
            self,
            async move {
                let supported = crate::matrix::supports_extended_profiles(&client)
                    .await
                    .unwrap_or(false);
                let status = if supported {
                    crate::matrix::my_status(&client).await
                } else {
                    None
                };
                (supported, status)
            },
            move |view, (supported, status)| {
                view.show_published_status(generation, supported, status);
            },
        );
    }

    pub(super) fn show_published_status(
        &self,
        generation: u64,
        supported: bool,
        status: Option<(String, String)>,
    ) {
        if !crate::matrix::session_is(generation) {
            return;
        }
        let imp = self.imp();
        imp.status_box.set_visible(supported);
        let Some((emoji, text)) = status else {
            return;
        };
        imp.status_emoji_button.set_label(if emoji.is_empty() {
            NO_STATUS_EMOJI
        } else {
            &emoji
        });
        imp.personal_message.set_text(&text);
        crate::settings::PERSONAL_MESSAGE.set(&text);
        imp.published_status.replace(Some((emoji, text)));
    }

    pub(super) fn show_account_profile(
        &self,
        generation: u64,
        profile: Result<crate::matrix::AccountProfile, matrix_sdk::Error>,
        bare: &crate::matrix::AccountProfile,
    ) {
        if !crate::matrix::session_is(generation) {
            return;
        }
        let imp = self.imp();
        let profile = match profile {
            Ok(profile) => profile,
            Err(error) => {
                tracing::warn!(%error, "failed to load profile");
                if imp.identity_name.label().is_empty() {
                    imp.identity_name.set_label(&bare.display_name);
                }
                return;
            }
        };
        imp.identity_name.set_label(&profile.display_name);
        crate::onboarding::checklist_card::set_account_has_avatar(profile.avatar.is_some());
        for avatar in [&imp.identity_avatar, &imp.icon_strip_identity_avatar] {
            avatar.set_text(Some(&profile.display_name));
        }
        if let Some(bytes) = profile.avatar {
            // Decoded off the GTK thread and capped, as the avatar comes from a server.
            let decode = crate::models::decode_avatar(bytes);
            crate::support::widgets::when_ready(self, decode, move |view, picture| {
                if !crate::matrix::session_is(generation) {
                    return;
                }
                let imp = view.imp();
                for avatar in [&imp.identity_avatar, &imp.icon_strip_identity_avatar] {
                    avatar.set_custom_image(picture.as_ref());
                }
            });
        }
    }

    pub(crate) fn set_header_bar(&self, menu: Option<&gtk::MenuButton>, at_end: bool) {
        let imp = self.imp();
        imp.header_menu_slot.set_child(menu);
        imp.header_menu_slot.set_visible(menu.is_some());
        for (controls, here) in [
            (&imp.header_start_controls, !at_end),
            (&imp.header_end_controls, at_end),
        ] {
            controls.set_visible(here && menu.is_some() && !controls.is_empty());
        }
    }

    fn refresh_day_line(&self) {
        let line = crate::support::time::local_day_line();
        self.imp().day_label.set_label(&line);
        self.imp().day_label.set_visible(!line.is_empty());
    }

    fn start_day_clock(&self) {
        if self.imp().day_clock.replace(true) {
            return;
        }
        self.schedule_day_line();
    }

    fn schedule_day_line(&self) {
        let wait = glib::DateTime::now_local().map_or(3600, |now| {
            crate::support::time::seconds_to_next_hour(now.minute(), now.second())
        });
        glib::timeout_add_seconds_local_once(
            wait,
            weak!(self as view, move || {
                view.refresh_day_line();
                view.schedule_day_line();
            }),
        );
    }

    // Registered once, as the handler lives on the application.
    fn watch_profile_changes(&self) {
        if self.imp().profile_watch.get() {
            return;
        }
        self.imp().profile_watch.set(true);
        let note = self.imp().recovery_note.get();
        note.set_dismissible(true);
        note.connect_dismissed(|_| dismiss_banner(crate::matrix::current_session_generation()));
        crate::application::listen(
            self,
            crate::application::Signal::Profile,
            weak!(self as view, move || {
                let client = view.imp().client.borrow().clone();
                if let Some(client) = client {
                    view.set_account(&client);
                }
            }),
        );
    }

    pub(crate) fn set_account(&self, client: &Client) {
        self.imp().client.replace(Some(client.clone()));
        self.set_sensitive(true);
        self.watch_profile_changes();
        self.load_published_status(client);
        self.rebuild_spaces();
        self.refresh_day_line();
        self.start_day_clock();
        let profile_client = client.clone();
        let bare = crate::matrix::AccountProfile::bare(client);
        let generation = crate::matrix::current_session_generation();
        crate::support::widgets::on_tokio_ok(
            self,
            async move { crate::matrix::account_profile(&profile_client).await },
            move |view, profile| view.show_account_profile(generation, profile, &bare),
        );

        // The recovery state is `Checking` after login until sync settles.
        let user_id = client
            .user_id()
            .map(ToString::to_string)
            .unwrap_or_default();
        self.stop_recovery_watch();
        let mut recovery = crate::matrix::watch_recovery(client);
        let task = glib::spawn_future_local(weak!(self as view, async move {
            while let Some(affordance) = recovery.recv().await {
                view.imp().current_recovery.set(affordance);
                let note = view.imp().recovery_note.get();
                let copy = crate::matrix::recovery_banner_copy(affordance);
                if let (Some((title, button)), false) = (copy, banner_dismissed(generation)) {
                    note.set_icon_name(Some("channel-secure-symbolic"));
                    note.set_title(&title);
                    note.set_button_label(Some(&button));
                    note.set_revealed(true);
                } else {
                    note.set_revealed(false);
                }
                match affordance {
                    crate::matrix::RecoveryAffordance::Unlock
                        if !view.imp().auto_recovery_prompted.replace(true)
                            && first_prompt_of_session(generation) =>
                    {
                        view.prompt_recovery_when_free(generation);
                    }
                    crate::matrix::RecoveryAffordance::Create
                        if !view.imp().auto_recovery_prompted.replace(true)
                            && first_prompt_of_session(generation) =>
                    {
                        view.offer_recovery_when_free(user_id.clone(), generation);
                    }
                    _ => {}
                }
            }
        }));
        self.imp().recovery_task.replace(Some(task));
    }

    // Waits while onboarding is on screen, as the dialog would cover it.
    fn prompt_recovery_when_free(&self, generation: u64) {
        if !crate::matrix::session_is(generation) {
            return;
        }
        if !crate::onboarding::busy() {
            self.prompt_recovery();
            return;
        }
        glib::timeout_add_seconds_local_once(
            2,
            weak!(self as view, move || view
                .prompt_recovery_when_free(generation)),
        );
    }

    pub(crate) fn prompt_recovery(&self) {
        self.present_recovery_dialog("", None);
    }

    fn present_recovery_dialog(&self, prefill: &str, error: Option<&str>) {
        let Some(client) = self.imp().client.borrow().clone() else {
            return;
        };
        let entry = recovery_key_entry(prefill);
        let subtitle = error.map_or_else(
            || {
                gettext(
                    "Enter your recovery key to unlock encrypted messages from before you signed in on this device.",
                )
            },
            ToOwned::to_owned,
        );
        let dialog =
            adw::AlertDialog::new(Some(&gettext("Unlock encrypted history")), Some(&subtitle));
        dialog.set_extra_child(Some(&entry));
        dialog.add_response("cancel", &gettext("Cancel"));
        dialog.add_response("device", &gettext("Use Another Device"));
        dialog.add_response("reset", &gettext("Reset Identity…"));
        dialog.add_response("unlock", &gettext("Unlock"));
        dialog.set_response_appearance("unlock", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("unlock"));
        dialog.set_close_response("cancel");

        dialog.connect_response(
            None,
            glib::clone!(
                #[weak(rename_to = view)]
                self,
                #[weak]
                entry,
                move |_, response| {
                    if response == "device" {
                        view.verify_with_another_device(|| ());
                        return;
                    }
                    if response == "reset" {
                        crate::logging::warn_err(
                            "app.security action not found",
                            view.activate_action("app.security", None),
                        );
                        return;
                    }
                    if response != "unlock" {
                        return;
                    }
                    let key = entry.text().trim().to_owned();
                    if key.is_empty() {
                        return;
                    }
                    let (client, attempt) = (client.clone(), key.clone());
                    let generation = crate::matrix::current_session_generation();
                    let recover = async move { crate::matrix::recover(&client, attempt).await };
                    crate::support::widgets::on_tokio_ok(&view, recover, move |view, result| {
                        // A late answer must not put the old key in front of another session.
                        if !crate::matrix::session_is(generation) {
                            return;
                        }
                        match result {
                            Ok(()) => {
                                view.imp().recovery_note.set_revealed(false);
                                crate::logging::warn_err(
                                    "failed to start decryption retry",
                                    gtk::prelude::WidgetExt::activate_action(
                                        view,
                                        "app.retry-decryption",
                                        None,
                                    ),
                                );
                            }
                            Err(error) => {
                                tracing::warn!(%error, "recovery failed");
                                view.present_recovery_dialog(
                                    &key,
                                    Some(&gettext(
                                        "That key didn't work. Check the key, then try again.",
                                    )),
                                );
                            }
                        }
                    });
                }
            ),
        );

        crate::support::dialog::close_on_ctrl_w(&dialog);
        dialog.present(Some(self));
    }

    // `answered` runs before the request, so the control that asked can wait and send only one.
    pub(crate) fn verify_with_another_device(&self, answered: impl FnOnce() + 'static) {
        let Some(client) = self.imp().client.borrow().clone() else {
            answered();
            return;
        };
        let session = crate::matrix::current_session_generation();
        crate::support::widgets::when_ready(
            self,
            crate::support::runtime::spawn_tokio_try(async move {
                crate::matrix::start_self_verification(client).await
            }),
            move |view, started| {
                answered();
                // No dialog for an ended session or over a closed window.
                if !crate::matrix::session_is(session) || !crate::support::widgets::shown(view) {
                    return;
                }
                match started {
                    Ok((updates, control)) => {
                        let dialog = crate::dialogs::verification::VerificationDialog::default();
                        dialog.start(updates, control);
                        dialog.present(Some(view));
                    }
                    Err(error) => {
                        tracing::warn!(%error, "self-verification failed to start");
                        view.present_recovery_dialog(
                            "",
                            Some(&gettext(
                                "No other device answered. Sign in on another device first, or use the recovery key.",
                            )),
                        );
                    }
                }
            },
        );
    }
}

fn recovery_key_entry(prefill: &str) -> gtk::PasswordEntry {
    let entry = gtk::PasswordEntry::new();
    entry.set_show_peek_icon(true);
    entry.set_activates_default(true);
    entry.set_text(prefill);
    entry
}

// `None` if the homeserver already has the status. The placeholder emoji is not a choice.
fn status_to_publish(
    shown_emoji: &str,
    text: &str,
    published: Option<&(String, String)>,
) -> Option<(String, String)> {
    let emoji = if shown_emoji == NO_STATUS_EMOJI {
        ""
    } else {
        shown_emoji.trim()
    };
    let status = (emoji.to_owned(), text.trim().to_owned());
    (published != Some(&status)).then_some(status)
}

fn left_empty(status: &(String, String), published: Option<&(String, String)>) -> bool {
    published.is_none() && status.0.is_empty() && status.1.is_empty()
}

#[cfg(test)]
mod header_tests {
    use super::{left_empty, status_to_publish, NO_STATUS_EMOJI};

    #[test]
    fn cleared_status_asks_parent() {
        let empty = (String::new(), String::new());
        let held = ("☕".to_owned(), "lunch".to_owned());
        assert!(left_empty(&empty, None));
        assert!(!left_empty(&held, None));
        assert!(!left_empty(&empty, Some(&held)), "clearing is a change");
    }

    #[test]
    fn unchanged_status_not_resent() {
        let held = ("☕".to_owned(), "Away for lunch".to_owned());
        assert_eq!(
            status_to_publish("☕", " Away for lunch ", Some(&held)),
            None
        );
        assert_eq!(
            status_to_publish("☕", "Back", Some(&held)),
            Some(("☕".to_owned(), "Back".to_owned()))
        );
        assert_eq!(
            status_to_publish(NO_STATUS_EMOJI, "", None),
            Some((String::new(), String::new())),
            "unknown status goes out"
        );
        let empty = (String::new(), String::new());
        assert_eq!(status_to_publish(NO_STATUS_EMOJI, "", Some(&empty)), None);
    }
}

#[cfg(test)]
mod presence_tests {
    use adw::subclass::prelude::*;
    use gtk::prelude::*;

    use super::RosterView;

    #[test]
    fn pill_offers_hidden_offline_orb() {
        skip_without_gtk!();
        let view = RosterView::default();
        view.apply_presence(crate::settings::HIDDEN_PRESENCE);
        let imp = view.imp();
        assert_eq!(imp.presence_label.label(), "Hidden");
        assert!(imp.presence_orb.has_css_class("offline"));
        view.apply_presence("away");
        assert_eq!(imp.presence_label.label(), "Away");
        assert!(!imp.presence_orb.has_css_class("offline"));
    }

    #[test]
    fn stay_hidden_shows_hidden() {
        if !crate::test_support::use_build_schema() {
            return;
        }
        skip_without_gtk!();
        crate::settings::PRESENCE.set("online");
        crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        let view = RosterView::default();
        assert_eq!(view.imp().presence_label.label(), "Hidden");
        crate::support::parent_lock::hold(None);
        let view = RosterView::default();
        assert_eq!(view.imp().presence_label.label(), "Available");
    }

    #[test]
    fn strip_menu_adds_mark_all_read() {
        skip_without_gtk!();
        let view = RosterView::default();
        let model = view
            .imp()
            .icon_strip_identity_button
            .menu_model()
            .expect("a strip menu");
        let menu = crate::support::menu_case::rules::sections(&model);
        assert_eq!(
            crate::support::menu_case::rules::plain_labels(&menu),
            [
                vec!["Available", "Away", "Hidden"],
                vec!["Account", "Saved Messages"],
                vec!["Mark All as Read"]
            ]
        );
    }

    #[test]
    fn name_menu_states_then_account() {
        skip_without_gtk!();
        let view = RosterView::default();
        let model = view
            .imp()
            .presence_button
            .menu_model()
            .expect("a name menu");
        let menu = crate::support::menu_case::rules::sections(&model);
        assert_eq!(
            crate::support::menu_case::rules::plain_labels(&menu),
            [
                vec!["Available", "Away", "Hidden"],
                vec!["Account", "Saved Messages"]
            ]
        );
    }
}

#[cfg(test)]
mod recovery_tests {
    use gtk::prelude::*;

    #[test]
    fn recovery_key_field_hides_key() {
        skip_without_gtk!();
        let entry = super::recovery_key_entry("EsTc 1234");
        assert!(entry.shows_peek_icon());
        assert_eq!(entry.text(), "EsTc 1234", "failed attempt keeps key");
        let text = entry
            .first_child()
            .and_downcast::<gtk::Text>()
            .expect("the text of the field");
        assert!(!text.property::<bool>("visibility"));
    }
}

#[cfg(test)]
mod session_tests {
    use adw::subclass::prelude::*;

    use super::RosterView;

    fn ended_generation() -> u64 {
        crate::matrix::set_session_active(true);
        let old = crate::matrix::current_session_generation();
        // A sign-out retires the session. The next sign-in is active.
        crate::matrix::retire_session_generation();
        old
    }

    #[test]
    fn ended_session_profile_empties_header() {
        skip_without_gtk!();
        let view = RosterView::default();
        let bare = crate::matrix::AccountProfile::bare(&crate::test_support::offline_client());
        let old = ended_generation();
        let profile = || crate::matrix::AccountProfile {
            display_name: "Old Alice".to_owned(),
            user_id: "@alice:example.org".to_owned(),
            avatar: None,
        };
        view.show_account_profile(old, Ok(profile()), &bare);
        assert_eq!(view.imp().identity_name.label(), "");
        view.show_account_profile(old, Err(matrix_sdk::Error::InsufficientData), &bare);
        assert_eq!(view.imp().identity_name.label(), "");

        let now = crate::matrix::current_session_generation();
        view.show_account_profile(now, Ok(profile()), &bare);
        let shown = view.imp().identity_name.label();
        crate::matrix::set_session_active(false);
        assert_eq!(shown, "Old Alice", "the current session writes");
    }

    #[test]
    fn ended_session_status_not_kept() {
        skip_without_gtk!();
        let view = RosterView::default();
        let old = ended_generation();
        view.show_published_status(old, true, Some(("🍕".to_owned(), "lunch".to_owned())));
        let imp = view.imp();
        let held = imp.published_status.borrow().clone();
        let text = gtk::prelude::EditableExt::text(&*imp.personal_message).to_string();
        crate::matrix::set_session_active(false);
        assert_eq!(held, None);
        assert_eq!(text, "");
    }
}

thread_local! {
    static DISMISSED: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

fn dismiss_banner(generation: u64) {
    DISMISSED.with(|dismissed| dismissed.set(Some(generation)));
}

fn banner_dismissed(generation: u64) -> bool {
    DISMISSED.with(|dismissed| dismissed.get() == Some(generation))
}

thread_local! {
    static PROMPTED: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

fn first_prompt_of_session(generation: u64) -> bool {
    PROMPTED.with(|prompted| prompted.replace(Some(generation)) != Some(generation))
}

#[cfg(test)]
mod prompt_tests {
    #[test]
    fn banner_dismissal_is_per_session() {
        assert!(!super::banner_dismissed(u64::MAX - 3));
        super::dismiss_banner(u64::MAX - 3);
        assert!(super::banner_dismissed(u64::MAX - 3));
        assert!(!super::banner_dismissed(u64::MAX - 4), "the next session");
    }

    #[test]
    fn recovery_prompt_once_per_session() {
        assert!(super::first_prompt_of_session(u64::MAX - 1));
        assert!(
            !super::first_prompt_of_session(u64::MAX - 1),
            "a second window"
        );
        assert!(
            super::first_prompt_of_session(u64::MAX - 2),
            "the next session"
        );
    }
}
