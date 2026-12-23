use std::cell::{OnceCell, RefCell};

use sourceview::prelude::{BufferExt, ViewExt};

use super::slash::{SPOILER_CLOSE, SPOILER_OPEN};
use super::*;

mod state;
pub(crate) use state::{
    rewatch, CompletionData, EarlierState, FocusState, NoticeState, PickerState, ReadPosition,
    ScrollState,
};

#[derive(Default, gtk::CompositeTemplate)]
#[template(resource = "/io/github/ceearrbee/Breve/chat.ui")]
pub struct ChatView {
    #[template_child]
    pub toasts: TemplateChild<adw::ToastOverlay>,
    #[template_child]
    pub stack: TemplateChild<gtk::Stack>,
    #[template_child]
    pub composer_column: TemplateChild<gtk::Box>,
    #[template_child]
    pub backfill_revealer: TemplateChild<gtk::Revealer>,
    #[template_child]
    pub backfill_label: TemplateChild<gtk::Label>,
    pub(crate) backfill: super::backfill::BackfillState,
    pub(crate) focus: FocusState,
    #[template_child]
    pub successor_card: TemplateChild<crate::support::notice::Notice>,
    #[template_child]
    pub identity_note: TemplateChild<crate::support::notice::Notice>,
    #[template_child]
    pub invite_note: TemplateChild<crate::support::notice::Notice>,
    #[template_child]
    pub start_note: TemplateChild<crate::support::notice::Notice>,
    #[template_child]
    pub removal_card: TemplateChild<crate::support::notice::Notice>,
    #[template_child]
    pub server_notice_card: TemplateChild<crate::support::notice::Notice>,
    pub(crate) composer_lent: std::cell::Cell<bool>,
    /// An input method holds uncommitted text, so its keys go to the input method.
    pub(crate) composer_preedit: std::cell::Cell<bool>,
    #[template_child]
    pub show_technical_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub retry_load_button: TemplateChild<gtk::Button>,
    pub(crate) load_failed: std::cell::Cell<bool>,
    #[template_child]
    pub scrolled: TemplateChild<gtk::ScrolledWindow>,
    #[template_child]
    pub timeline_list: TemplateChild<gtk::ListView>,
    #[template_child]
    pub jump_revealer: TemplateChild<gtk::Revealer>,
    #[template_child]
    pub jump_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub new_activity_revealer: TemplateChild<gtk::Revealer>,
    #[template_child]
    pub unread_jump_revealer: TemplateChild<gtk::Revealer>,
    #[template_child]
    pub unread_jump_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub new_activity_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub drop_revealer: TemplateChild<gtk::Revealer>,
    #[template_child]
    pub return_revealer: TemplateChild<gtk::Revealer>,
    #[template_child]
    pub return_back: TemplateChild<gtk::Button>,
    #[template_child]
    pub return_newest: TemplateChild<gtk::Button>,
    pub(crate) new_activity: std::cell::Cell<bool>,
    #[template_child]
    pub expression_button: TemplateChild<gtk::MenuButton>,
    #[template_child]
    pub attach_button: TemplateChild<gtk::MenuButton>,
    #[template_child]
    pub lock_button: TemplateChild<gtk::MenuButton>,
    #[template_child]
    pub lock_popover: TemplateChild<gtk::Popover>,
    #[template_child]
    pub lock_box: TemplateChild<gtk::Box>,
    #[template_child]
    pub lock_meaning: TemplateChild<gtk::Label>,
    #[template_child]
    pub lock_verified: TemplateChild<gtk::Label>,
    pub(crate) lock: std::cell::Cell<crate::domain::trust_text::RoomLock>,
    #[template_child]
    pub attach_media_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub attach_file_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub poll_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub location_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub format_button: TemplateChild<gtk::MenuButton>,
    #[template_child]
    pub format_bold_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub format_italic_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub format_strikethrough_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub format_code_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub format_quote_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub format_underline_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub format_spoiler_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub format_color_button: TemplateChild<gtk::MenuButton>,
    #[template_child]
    pub typing_label: TemplateChild<gtk::Label>,
    #[template_child]
    pub typing_names: TemplateChild<gtk::Box>,
    #[template_child]
    pub typing_bar: TemplateChild<gtk::Box>,
    #[template_child]
    pub message_entry: TemplateChild<sourceview::View>,
    #[template_child]
    pub composer_placeholder: TemplateChild<gtk::Label>,
    #[template_child]
    pub send_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub send_later_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub voice_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub voice_bar: TemplateChild<gtk::Box>,
    #[template_child]
    pub voice_time: TemplateChild<gtk::Label>,
    #[template_child]
    pub voice_wave: TemplateChild<gtk::DrawingArea>,
    #[template_child]
    pub voice_play_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub voice_delete_button: TemplateChild<gtk::Button>,
    #[template_child]
    pub voice_send_button: TemplateChild<gtk::Button>,
    pub(crate) voice: RefCell<crate::chat::voice::Session>,
    #[template_child]
    pub composer_bar: TemplateChild<gtk::Box>,
    #[template_child]
    pub composer_box: TemplateChild<super::composer::row::ComposerRow>,
    #[template_child]
    pub composer_field: TemplateChild<adw::Bin>,
    #[template_child]
    pub editing_banner: TemplateChild<gtk::Revealer>,
    #[template_child]
    pub compose_banner_label: TemplateChild<gtk::Label>,
    #[template_child]
    pub reply_banner_name: TemplateChild<gtk::Label>,
    #[template_child]
    pub reply_banner_preview: TemplateChild<gtk::Label>,
    #[template_child]
    pub reply_banner_thumb: TemplateChild<gtk::Picture>,
    #[template_child]
    pub reply_mention_toggle: TemplateChild<gtk::ToggleButton>,
    #[template_child]
    pub editing_cancel: TemplateChild<gtk::Button>,
    #[template_child]
    pub composer_preview_revealer: TemplateChild<gtk::Revealer>,
    #[template_child]
    pub composer_preview_thumb: TemplateChild<gtk::Overlay>,
    #[template_child]
    pub composer_preview_image: TemplateChild<gtk::Picture>,
    #[template_child]
    pub composer_preview_site: TemplateChild<gtk::Label>,
    #[template_child]
    pub composer_preview_title: TemplateChild<gtk::Label>,
    #[template_child]
    pub composer_preview_dismiss: TemplateChild<gtk::Button>,
    pub(crate) picker: PickerState,
    pub(crate) log: OnceCell<TimelineLog>,
    pub(crate) earlier: EarlierState,
    pub(crate) filtered: OnceCell<gtk::FilterListModel>,
    /// `None` means recompute.
    pub(crate) content_present: std::cell::Cell<Option<bool>>,
    pub(crate) filter: OnceCell<gtk::CustomFilter>,
    pub(crate) show_technical: std::cell::Cell<bool>,
    pub(crate) event_choices: std::cell::Cell<crate::models::RoomEventChoices>,
    pub(crate) identities_watch: std::cell::Cell<bool>,
    pub(crate) opened: std::cell::Cell<bool>,
    pub(crate) typing_generation: crate::support::generation::Generation,
    /// Bumped on view reset. An older diff pump must stop, as its indices refer to the old store.
    pub(crate) timeline_generation: crate::support::generation::Generation,
    /// Bumped when the view leaves its conversation. A trim doesn't bump it.
    pub(crate) compose_generation: crate::support::generation::Generation,
    pub(crate) bound_window: std::cell::Cell<Option<(u32, u32)>>,
    pub(crate) media_sweep_trigger: OnceCell<Box<dyn Fn()>>,
    pub(crate) thread_root: RefCell<Option<matrix_sdk::ruma::OwnedEventId>>,
    pub(crate) repair_key: RefCell<String>,
    /// Limits event cache repair to once per conversation, so a broken store doesn't reopen the
    /// room in a loop.
    pub(crate) cache_repaired: std::cell::Cell<bool>,
    /// A thread view skips the thread-summary poll, which keeps the "N replies" badge off the root
    /// in its own thread.
    pub(crate) is_thread: std::cell::Cell<bool>,
    pub(crate) scroll: ScrollState,
    pub(crate) read: ReadPosition,
    pub(crate) reage_timer: RefCell<Option<glib::SourceId>>,
    /// A room switch must abort it, or each open adds another live loop writing the old room's
    /// typing text.
    pub(crate) typing_watch: RefCell<Option<glib::JoinHandle<()>>>,
    pub(crate) send_error_watch: RefCell<Option<glib::JoinHandle<()>>>,
    pub(crate) notices: NoticeState,
    pub(crate) pending_updates: std::cell::Cell<crate::settings::ChatUpdates>,
    /// History is the largest load, so an out-of-sight open waits for map.
    pub(crate) pending_timeline:
        RefCell<Option<(matrix_sdk::Room, Option<matrix_sdk::ruma::OwnedEventId>)>>,
    pub(crate) trim: super::trim::TrimState,
    pub(crate) window_active_watch:
        RefCell<Option<(glib::WeakRef<gtk::Window>, glib::SignalHandlerId)>>,
    pub(crate) tab_grid_watch:
        RefCell<Option<(glib::WeakRef<adw::TabOverview>, glib::SignalHandlerId)>>,
    pub(crate) after_grid: RefCell<Option<glib::SourceId>>,
    pub(crate) command: RefCell<Option<CommandSender>>,
    pub(crate) room: RefCell<Option<RoomObject>>,
    pub(crate) avatar_zoom: std::cell::Cell<f64>,
    pub(crate) on_open_thread: RefCell<Option<super::OpenThreadHandler>>,
    /// Remove on dispose: `gio::Settings` is global, so a closed tab's handler would outlive it.
    pub(crate) settings_watch: RefCell<Option<glib::SignalHandlerId>>,
    pub(crate) composer: super::composer::ComposerState,
}

impl std::fmt::Debug for ChatView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatView").finish_non_exhaustive()
    }
}

#[glib::object_subclass]
impl ObjectSubclass for ChatView {
    const NAME: &'static str = "ChatView";
    type Type = super::ChatView;
    type ParentType = adw::Bin;

    fn class_init(klass: &mut Self::Class) {
        sourceview::View::ensure_type();
        super::composer::row::ComposerRow::ensure_type();
        crate::support::notice::Notice::ensure_type();
        klass.bind_template();
    }

    fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
        obj.init_template();
    }
}

impl ChatView {
    /// Dropping a loop's channel ends the backend task and its SDK subscription.
    pub(crate) fn stop_watches(&self) {
        for watch in [
            &self.typing_watch,
            &self.notices.successor_watch,
            &self.notices.removal_watch,
            &self.notices.partner_invite_watch,
            &self.notices.identity_watch,
            &self.send_error_watch,
        ] {
            if let Some(handle) = watch.take() {
                handle.abort();
            }
        }
    }
}

impl ObjectImpl for ChatView {
    fn dispose(&self) {
        self.stop_watches();
        self.obj().stop_server_notice_watch();
        self.obj().reset_backfill();
        if let Some(source) = self.reage_timer.take() {
            source.remove();
        }
        self.obj().cancel_trim();
        self.obj().drop_recording();
        if let Some(id) = self.settings_watch.take() {
            crate::settings::disconnect(id);
        }
        // The completion popover is a child of the composer text view, so unparent it before that
        // view is disposed.
        if let Some(popover) = self.composer.mention_popover.get() {
            popover.unparent();
        }
        self.obj().unwatch_window_active();
    }

    #[expect(clippy::expect_used, reason = "build invariant")]
    fn constructed(&self) {
        self.parent_constructed();
        let obj = self.obj();
        self.avatar_zoom.set(1.0);
        self.stack.connect_visible_child_name_notify(glib::clone!(
            #[weak(rename_to = composer)]
            self.composer_column,
            move |stack| {
                let page = stack.visible_child_name();
                composer.set_visible(super::timeline::is_composer_visible(page.as_deref()));
            }
        ));
        let focus = gtk::EventControllerFocus::new();
        let ring = self.composer_box.get();
        focus.connect_enter(weak!(ring, move |_| ring.add_css_class("focused")));
        focus.connect_leave(weak!(ring, move |_| ring.remove_css_class("focused")));
        self.message_entry.add_controller(focus);
        self.typing_label
            .set_accessible_role(gtk::AccessibleRole::Status);
        // A log role, so assistive technology reads a new row as an update.
        self.timeline_list
            .set_accessible_role(gtk::AccessibleRole::Log);
        super::log_keys::install(&self.timeline_list, &*self.message_entry);
        self.message_entry
            .connect_map(weak!(obj as view, move |entry| {
                if view.imp().composer.focus_on_show.take() && !typing_elsewhere(entry) {
                    entry.grab_focus();
                }
            }));
        let log = TimelineLog::new();
        let earlier = TimelineLog::new_earlier();

        self.setup_timeline_model(&obj, &earlier, &log);
        self.setup_settings_watch(&obj);
        self.setup_scroll_handlers(&obj);
        self.setup_composer(&obj);
        self.successor_card
            .connect_button_clicked(weak!(obj, move |_| obj.go_to_successor()));
        self.identity_note
            .connect_button_clicked(weak!(obj, move |_| obj.accept_identity_change()));
        self.identity_note
            .connect_link_clicked(weak!(obj, move |_| obj.open_first_changed_profile()));
        self.removal_card
            .connect_button_clicked(weak!(obj, move |_| obj.close_after_removal()));
        self.invite_note
            .connect_button_clicked(weak!(obj, move |_| obj.invite_partner_again()));
        Self::setup_drop_target(&obj);

        obj.connect_map(super::ChatView::on_map);
        obj.connect_unmap(super::ChatView::on_unmap);

        self.log.set(log).expect("log is set once");
        self.earlier
            .log
            .set(earlier)
            .expect("the earlier log is set once");
    }
}

impl ChatView {
    fn setup_timeline_model(
        &self,
        obj: &super::ChatView,
        earlier: &TimelineLog,
        log: &TimelineLog,
    ) {
        let filter = gtk::CustomFilter::new(glib::clone!(
            #[weak]
            obj,
            #[upgrade_or]
            true,
            move |item| {
                let Some(item) = item.downcast_ref::<TimelineItemObject>() else {
                    return true;
                };
                let kind = item.kind();
                if item.earlier()
                    && !crate::domain::earlier_room::is_showing_earlier_row(
                        kind == ItemKind::UnreadDivider,
                    )
                {
                    return false;
                }
                let choices = if kind == ItemKind::Technical {
                    obj.imp().event_choices.get()
                } else {
                    crate::models::RoomEventChoices::default()
                };
                crate::models::row_visible(
                    kind,
                    item.room_event_class(),
                    obj.imp().show_technical.get(),
                    choices,
                ) && !item.tech_collapsed()
            }
        ));
        // The earlier room's rows go first.
        let parts = gtk::gio::ListStore::new::<gtk::gio::ListModel>();
        parts.append(&earlier.model());
        parts.append(&log.model());
        let flat = gtk::FlattenListModel::new(Some(parts));
        let filtered = gtk::FilterListModel::new(Some(flat), Some(filter.clone()));
        self.timeline_list
            .set_model(Some(&gtk::NoSelection::new(Some(filtered.clone()))));
        self.timeline_list.set_factory(Some(&row_factory(obj)));
        obj.apply_message_style();
        filtered.connect_items_changed(weak!(obj, move |_, _, _, _| {
            obj.invalidate_content_present();
            obj.follow_reply_target();
        }));
        let _ = self.filtered.set(filtered);
        let _ = self.filter.set(filter);
        self.stack.set_visible_child_name("empty");
        if let Some(page) = self.stack.child_by_name("empty") {
            crate::support::advanced::hide_blocked_launchers(&page);
        }
    }

    fn setup_settings_watch(&self, obj: &super::ChatView) {
        let id = crate::settings::connect_changed(
            "chat-view",
            crate::settings::CHAT_VIEW_KEYS,
            weak!(obj, move |keys| {
                // Apply only what the keys ask for. A factory rebuild is slow and a composer key
                // must never cause one.
                obj.apply_settings_update(crate::settings::chat_updates(keys));
            }),
        );
        self.settings_watch.replace(id);

        self.show_technical_button
            .connect_clicked(weak!(obj, move |_| obj.set_technical(true)));

        self.retry_load_button
            .connect_clicked(weak!(obj, move |_| obj.reopen()));
    }

    // Skip the follow-scroll on `upper` and `page-size` while our own scroll runs, as it moves
    // `upper`. Never ignore `value-changed`.
    fn setup_scroll_handlers(&self, obj: &super::ChatView) {
        // Natural height keeps an image from first measuring at its minimum.
        self.timeline_list
            .set_vscroll_policy(gtk::ScrollablePolicy::Natural);

        obj.watch_user_scroll();
        let adj = self.scrolled.vadjustment();
        adj.connect_value_changed(weak!(obj, move |_| obj.on_scroll_value_changed()));
        adj.connect_upper_notify(weak!(obj, move |_| obj.on_scroll_max_changed()));
        adj.connect_page_size_notify(weak!(obj, move |_| obj.on_scroll_max_changed()));

        self.jump_button
            .connect_clicked(weak!(obj, move |_| obj.animate_jump_to_latest()));
        self.new_activity_button
            .connect_clicked(weak!(obj, move |_| obj.animate_jump_to_latest()));
        self.unread_jump_button
            .connect_clicked(weak!(obj, move |_| obj.jump_to_first_unread()));
        obj.setup_return_pills();
        obj.follow_top_pills();
    }

    // Dropped files go through the confirm dialog, so nothing is sent unseen.
    fn setup_drop_target(obj: &super::ChatView) {
        let drop = gtk::DropTarget::new(glib::Type::INVALID, gdk::DragAction::COPY);
        drop.set_types(&[
            gdk::FileList::static_type(),
            gtk::gio::File::static_type(),
            gdk::Texture::static_type(),
        ]);
        drop.connect_drop(glib::clone!(
            #[weak]
            obj,
            #[upgrade_or]
            false,
            move |_, value, _, _| {
                obj.set_drop_active(false);
                if obj.refuses_sends() {
                    return false;
                }
                if let Ok(list) = value.get::<gdk::FileList>() {
                    obj.stage_chosen_and_confirm(crate::support::files::chosen_of_files(
                        &list.files(),
                    ));
                    return true;
                }
                if let Ok(file) = value.get::<gtk::gio::File>() {
                    obj.stage_chosen_and_confirm(vec![crate::support::files::Chosen::of(&file)]);
                    return true;
                }
                if let Ok(texture) = value.get::<gdk::Texture>() {
                    obj.stage_texture(&texture);
                    return true;
                }
                false
            }
        ));
        drop.connect_enter(glib::clone!(
            #[weak]
            obj,
            #[upgrade_or]
            gdk::DragAction::COPY,
            move |_, _, _| {
                if obj.refuses_sends() {
                    return gdk::DragAction::empty();
                }
                obj.set_drop_active(true);
                gdk::DragAction::COPY
            }
        ));
        drop.connect_leave(weak!(obj, move |_| obj.set_drop_active(false)));
        obj.add_controller(drop);
    }

    fn setup_composer(&self, obj: &super::ChatView) {
        {
            self.message_entry.set_show_line_numbers(false);
            self.message_entry.set_highlight_current_line(false);
            // Set no style scheme: the default light code scheme would override `@view_bg_color`.
            if let Some(buffer) = self
                .message_entry
                .buffer()
                .downcast_ref::<sourceview::Buffer>()
            {
                buffer.set_style_scheme(None::<&sourceview::StyleScheme>);
            }
        }
        self.message_entry.set_monospace(false);
        super::composer::field::install(&self.composer_field);
        super::composer::field::connect_reflowed(
            &self.composer_field,
            weak!(obj, move || obj.queue_composer_avatars()),
        );
        let adapter = super::spellcheck::attach(
            &self.message_entry,
            crate::settings::SPELLCHECK_ENABLED.get(),
        );
        self.composer.spell_adapter.replace(Some(adapter));
        super::wysiwyg::install(&self.message_entry.buffer());
        super::mention_pill::install(&self.message_entry.buffer());
        obj.build_expression_picker();
        self.setup_composer_typing(obj);
        self.setup_composer_buttons(obj);
        self.setup_composer_keys(obj);
    }

    fn setup_composer_typing(&self, obj: &super::ChatView) {
        self.message_entry
            .buffer()
            .connect_changed(weak!(obj, move |buffer| {
                if crate::settings::sends_typing_notices()
                    && !obj.imp().composer.restoring_draft.get()
                {
                    obj.send_command(TimelineCommand::Typing(buffer.char_count() > 0));
                }
                let imp = obj.imp();
                let text = obj.composer_text();
                imp.composer_placeholder
                    .set_visible(buffer.char_count() == 0);
                imp.send_button.set_sensitive(super::can_submit(&text));
                obj.save_draft_with(&text, super::drafts::set_while_typing);
                if !obj.imp().composer.restoring_draft.get() {
                    obj.update_mention_popover();
                }
                obj.queue_link_preview();
                // A tag is not an edit, so the repaint doesn't re-enter this handler.
                super::wysiwyg::repaint_text(buffer, &text);
                super::mention_pill::repaint_text(buffer, &text);
                obj.queue_composer_avatars();
            }));
    }

    fn setup_composer_buttons(&self, obj: &super::ChatView) {
        obj.setup_voice();
        obj.setup_encryption_badge();
        obj.setup_send_later();
        self.send_button
            .connect_clicked(weak!(obj, move |_| obj.send_message()));
        self.editing_cancel.connect_clicked(weak!(obj, move |_| obj
            .after_leaving_edit(super::ChatView::cancel_compose)));
        self.composer_preview_dismiss
            .connect_clicked(weak!(obj, move |_| obj.dismiss_link_preview()));
        for (button, kind) in [
            (&self.attach_media_button, AttachKind::Media),
            (&self.attach_file_button, AttachKind::AnyFile),
        ] {
            button.connect_clicked(weak!(obj, move |_| obj.pick_attachment(kind)));
        }
        self.poll_button
            .connect_clicked(weak!(obj as view, move |_| {
                view.imp().attach_button.popdown();
                view.present_poll_dialog_prefilled(String::new(), Vec::new());
            }));
        self.location_button
            .connect_clicked(weak!(obj as view, move |_| {
                view.imp().attach_button.popdown();
                view.share_location();
            }));

        // Underline and spoiler have no Markdown form and use the HTML tag, which the SDK converter
        // keeps.
        for (button, prefix, suffix) in [
            (&self.format_bold_button, "**", "**"),
            (&self.format_italic_button, "*", "*"),
            (&self.format_strikethrough_button, "~~", "~~"),
            (&self.format_underline_button, "<u>", "</u>"),
            (&self.format_spoiler_button, SPOILER_OPEN, SPOILER_CLOSE),
        ] {
            button.connect_clicked(weak!(obj, move |_| obj.apply_formatting(prefix, suffix)));
        }
        self.format_code_button
            .connect_clicked(weak!(obj, move |_| obj.apply_code()));
        self.format_quote_button
            .connect_clicked(weak!(obj, move |_| obj.apply_quote()));
        self.format_color_button
            .set_popover(Some(&obj.build_color_popover()));
        let keyed = [
            &self.format_bold_button,
            &self.format_italic_button,
            &self.format_strikethrough_button,
            &self.format_code_button,
            &self.format_underline_button,
            &self.format_quote_button,
        ];
        for (button, accel) in keyed.into_iter().zip(super::helpers::FORMAT_KEYS) {
            crate::support::keys::add_key_to_tooltip(&**button, accel);
        }
    }

    fn track_preedit(&self, obj: &super::ChatView) {
        self.message_entry
            .connect_preedit_changed(weak!(obj, move |_, preedit| obj
                .imp()
                .composer_preedit
                .set(!preedit.is_empty())));
        // An input method can drop its text on focus loss with no signal.
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(weak!(obj, move |_| obj.imp().composer_preedit.set(false)));
        self.message_entry.add_controller(focus);
    }

    fn setup_composer_keys(&self, obj: &super::ChatView) {
        self.track_preedit(obj);
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        key.connect_key_pressed(glib::clone!(
            #[weak]
            obj,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, keyval, keycode, mods| {
                use gtk::gdk::Key;
                if obj.imp().composer_preedit.get() {
                    return glib::Propagation::Proceed;
                }
                let shift = mods.contains(gtk::gdk::ModifierType::SHIFT_MASK);
                // Shift changes a punctuation key's symbol on some layouts, so the quote key reads
                // the key without Shift.
                let keyval =
                    match obj
                        .display()
                        .translate_key(keycode, gtk::gdk::ModifierType::empty(), 0)
                    {
                        Some((Key::period, ..)) if shift => Key::period,
                        _ => crate::support::keys::chord_key(&obj.display(), keyval, keycode, mods),
                    };
                if let Some(format) = super::helpers::formatting_shortcut(keyval, mods) {
                    obj.apply_formatting_shortcut(format);
                    return glib::Propagation::Stop;
                }
                match keyval {
                    Key::Return | Key::KP_Enter
                        if super::helpers::accepts_completion(mods) && obj.completion_open() =>
                    {
                        obj.accept_tab_completion();
                        glib::Propagation::Stop
                    }
                    Key::Escape if obj.completion_open() => {
                        obj.hide_mention_popover();
                        glib::Propagation::Stop
                    }
                    Key::Up
                        if super::helpers::plain_ctrl(mods)
                            && super::log_keys::focus_newest(&obj.imp().timeline_list) =>
                    {
                        glib::Propagation::Stop
                    }
                    Key::Return | Key::KP_Enter
                        if super::helpers::sends_on_enter(
                            mods,
                            crate::settings::send_on_enter(),
                        ) =>
                    {
                        obj.send_message();
                        glib::Propagation::Stop
                    }
                    Key::Tab if obj.accept_tab_completion() => glib::Propagation::Stop,
                    // Must come before the edit-last-message arm: a lone `/command` matches both,
                    // and the list wins.
                    Key::Down if obj.move_completion_selection(1) => glib::Propagation::Stop,
                    Key::Up if obj.move_completion_selection(-1) => glib::Propagation::Stop,
                    Key::BackSpace
                        if super::mention_pill::delete_unit(
                            &obj.imp().message_entry.buffer(),
                            true,
                        ) =>
                    {
                        glib::Propagation::Stop
                    }
                    Key::Delete
                        if super::mention_pill::delete_unit(
                            &obj.imp().message_entry.buffer(),
                            false,
                        ) =>
                    {
                        glib::Propagation::Stop
                    }
                    Key::Escape if obj.imp().composer.in_context() => {
                        obj.after_leaving_edit(super::ChatView::cancel_compose);
                        glib::Propagation::Stop
                    }
                    Key::Up
                        if !shift
                            && obj.composer_is_empty()
                            && !obj.imp().composer.in_context()
                            && obj.edit_last_own_message() =>
                    {
                        glib::Propagation::Stop
                    }
                    Key::v | Key::V
                        if super::helpers::plain_ctrl(mods) && obj.try_paste_image() =>
                    {
                        glib::Propagation::Stop
                    }
                    _ => glib::Propagation::Proceed,
                }
            }
        ));
        self.message_entry.add_controller(key);
    }
}

impl WidgetImpl for ChatView {}
impl BinImpl for ChatView {}

fn typing_elsewhere(entry: &sourceview::View) -> bool {
    entry
        .root()
        .and_then(|root| root.focus())
        .is_some_and(|focus| {
            (focus.is::<gtk::Text>() || focus.is::<gtk::TextView>())
                && focus != *entry.upcast_ref::<gtk::Widget>()
        })
}
