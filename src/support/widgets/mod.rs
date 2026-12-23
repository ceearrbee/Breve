use adw::prelude::*;
use gettextrs::gettext;
use gtk::gdk;

pub(crate) use super::owner_tasks::{
    after_request, on_tokio, on_tokio_ok, on_tokio_try, shown, when_ready,
};
pub(crate) use super::toast::toast_in_active_window;

pub(crate) fn boxed_list() -> gtk::ListBox {
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("boxed-list");
    list
}

pub(crate) trait SetClass: IsA<gtk::Widget> {
    fn set_class(&self, class: &str, on: bool) {
        if on {
            self.add_css_class(class);
        } else {
            self.remove_css_class(class);
        }
    }
}

impl<T: IsA<gtk::Widget>> SetClass for T {}

/// A screen reader reads a tooltip as a description and never as a name.
pub(crate) fn name_control(widget: &impl IsA<gtk::Widget>, name: &str) {
    widget.set_tooltip_text(Some(name));
    widget
        .as_ref()
        .update_property(&[gtk::accessible::Property::Label(name)]);
}

pub(crate) fn icon_button(icon: &str, label: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.add_css_class("flat");
    button.set_valign(gtk::Align::Center);
    name_control(&button, label);
    button
}

pub(crate) fn heading_label(text: &str, level: i32) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(text)
        .accessible_role(gtk::AccessibleRole::Heading)
        .build();
    label.update_property(&[gtk::accessible::Property::Level(level)]);
    label
}

pub(crate) fn add_copy_suffix(row: &adw::ActionRow) {
    let button = icon_button("edit-copy-symbolic", &gettext("Copy"));
    button.connect_clicked(weak!(row, move |button| {
        if let Some(text) = row.subtitle() {
            button.clipboard().set_text(&text);
            toast_near(button, &gettext("Text copied"));
        }
    }));
    row.add_suffix(&button);
}

/// The process-wide `gio::Settings` walks every listener on each write, so a closed widget must
/// remove its own.
pub(crate) fn settings_listener_for(
    owner: &impl IsA<gtk::Widget>,
    what: &'static str,
    keys: &'static [&'static str],
    callback: impl Fn(&[&'static str]) + 'static,
) {
    let Some(id) = crate::settings::connect_changed(what, keys, callback) else {
        return;
    };
    on_destroy(owner, move || crate::settings::disconnect(id));
}

pub(crate) fn on_destroy(owner: &impl IsA<gtk::Widget>, cleanup: impl FnOnce() + 'static) {
    let cleanup = std::cell::RefCell::new(Some(cleanup));
    owner.connect_destroy(move |_| {
        if let Some(cleanup) = cleanup.borrow_mut().take() {
            cleanup();
        }
    });
}

// A hide doesn't count as a close: it keeps the window realized.
pub(crate) fn on_close(window: &impl IsA<gtk::Widget>, then: impl FnOnce() + 'static) {
    let then = std::cell::RefCell::new(Some(then));
    window.connect_unrealize(move |_| {
        if let Some(then) = then.borrow_mut().take() {
            then();
        }
    });
}

/// For state that the window's closures reach only through a `Weak`. It drops on `unrealize`,
/// as `destroy` waits for the last reference, which `value` can hold.
pub(crate) fn hold_while_open<T: 'static>(window: &impl IsA<gtk::Widget>, value: T) {
    let held = std::cell::RefCell::new(Some(value));
    window.connect_unrealize(move |_| {
        let value = held.borrow_mut().take();
        drop(value);
    });
}

pub(crate) fn loading_row() -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(gettext("Loading…")).build();
    row.add_suffix(&adw::Spinner::new());
    row
}

pub(crate) fn note_row(text: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(glib::markup_escape_text(text))
        .css_classes(["dimmed"])
        .build();
    row.set_activatable(false);
    row
}

pub(crate) fn retry_row(text: &str, retry: impl Fn() + 'static) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(glib::markup_escape_text(text))
        .build();
    row.set_activatable(false);
    let button = gtk::Button::with_label(&gettext("Try Again"));
    button.set_valign(gtk::Align::Center);
    button.connect_clicked(move |_| retry());
    row.add_suffix(&button);
    row
}

/// A page already on screen loads at once: the stack shows its first page before any handler
/// connects.
pub(crate) fn load_on_first_selection(
    stack: &adw::ViewStack,
    page: &impl IsA<gtk::Widget>,
    load: impl Fn() + 'static,
) {
    let page = page.clone().upcast::<gtk::Widget>();
    let shown = stack.visible_child().as_ref() == Some(&page);
    if shown {
        load();
    }
    let loaded = std::rc::Rc::new(std::cell::Cell::new(shown));
    stack.connect_visible_child_notify(glib::clone!(
        #[weak]
        page,
        #[strong]
        loaded,
        move |stack| {
            if stack.visible_child().as_ref() != Some(&page) || loaded.replace(true) {
                return;
            }
            load();
        }
    ));
}

pub(crate) fn empty_box(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

#[expect(clippy::expect_used, reason = "build invariant")]
pub(crate) fn list_item(item: &glib::Object) -> &gtk::ListItem {
    item.downcast_ref::<gtk::ListItem>()
        .expect("a list factory item is a ListItem")
}

pub(crate) fn keep_parts<T: Clone + 'static>(item: &gtk::ListItem, parts: T) {
    // SAFETY: the key names `T`, so only `kept_parts::<T>` reads it, as `T`.
    unsafe { item.set_data(&parts_key::<T>(), parts) };
}

pub(crate) fn kept_parts<T: Clone + 'static>(item: &gtk::ListItem) -> Option<T> {
    // SAFETY: `keep_parts::<T>` is the one writer of this key, and stores a `T`.
    let parts = unsafe { item.data::<T>(&parts_key::<T>()) }?;
    // SAFETY: the data lives as long as `item`, which outlives this borrow.
    Some(unsafe { parts.as_ref() }.clone())
}

pub(crate) fn keep_bindings(item: &gtk::ListItem, bindings: Vec<glib::Binding>) {
    unbind_all(item);
    // SAFETY: `BINDINGS` is private here, and `unbind_all` reads it as the same type.
    unsafe { item.set_data(BINDINGS, bindings) };
}

pub(crate) fn unbind_all(item: &gtk::ListItem) {
    // SAFETY: `keep_bindings` stores only `Vec<glib::Binding>` under `BINDINGS`.
    if let Some(bindings) = unsafe { item.steal_data::<Vec<glib::Binding>>(BINDINGS) } {
        bindings.iter().for_each(glib::Binding::unbind);
    }
}

const BINDINGS: &str = "breve-item-bindings";

fn parts_key<T: 'static>() -> String {
    format!("breve-parts-{:?}", std::any::TypeId::of::<T>())
}

pub(crate) fn fill_senders(
    dropdown: &gtk::DropDown,
    ids: &[String],
    names: impl IntoIterator<Item = String>,
    chosen: Option<String>,
) {
    let mut all = vec![gettext("Anyone")];
    all.extend(names);
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    dropdown.set_model(Some(&gtk::StringList::new(&all)));
    let at = chosen
        .and_then(|id| ids.iter().position(|seen| *seen == id))
        .map_or(0, |at| at + 1);
    dropdown.set_selected(u32::try_from(at).unwrap_or(0));
}

pub(crate) fn chosen_sender(dropdown: &gtk::DropDown, ids: &[String]) -> Option<String> {
    let at = usize::try_from(dropdown.selected()).ok()?.checked_sub(1)?;
    ids.get(at).cloned()
}

pub(crate) fn connect_switch_row(row: &adw::SwitchRow, value: bool, store: fn(bool)) {
    row.set_active(value);
    row.connect_active_notify(move |row| store(row.is_active()));
}

pub(crate) fn connect_key_row(row: &adw::SwitchRow, key: crate::settings::Key<bool>) {
    row.set_active(key.get());
    row.connect_active_notify(move |row| key.set(row.is_active()));
}

pub(crate) fn connect_combo_row<C: crate::settings::StoredChoice>(
    row: &adw::ComboRow,
    value: C,
    store: impl Fn(C) + 'static,
) {
    row.set_selected(value.index());
    row.connect_selected_notify(move |row| {
        if let Some(value) = C::at(row.selected()) {
            store(value);
        }
    });
}

pub(crate) fn alert(
    heading: Option<&str>,
    body: Option<&str>,
    responses: &[(&str, &str)],
) -> adw::AlertDialog {
    let dialog = adw::AlertDialog::new(heading, body);
    dialog.add_responses(responses);
    if let Some((close, _)) = responses.first() {
        dialog.set_close_response(close);
    }
    crate::support::dialog::close_on_ctrl_w(&dialog);
    dialog
}

pub(crate) fn confirm_dialog(
    heading: &str,
    body: &str,
    verb: &str,
    appearance: adw::ResponseAppearance,
    on_yes: impl FnOnce() + 'static,
) -> adw::AlertDialog {
    let cancel = gettext("Cancel");
    let body = (!body.is_empty()).then_some(body);
    let dialog = alert(
        Some(heading),
        body,
        &[("cancel", &cancel), ("confirm", verb)],
    );
    dialog.set_response_appearance("confirm", appearance);
    dialog.set_default_response(Some("cancel"));
    let on_yes = std::cell::Cell::new(Some(on_yes));
    dialog.connect_response(None, move |_, response| {
        if response == "confirm" {
            if let Some(on_yes) = on_yes.take() {
                on_yes();
            }
        }
    });
    dialog
}

pub(crate) fn confirm(
    parent: &impl IsA<gtk::Widget>,
    heading: &str,
    body: &str,
    verb: &str,
    on_yes: impl FnOnce() + 'static,
) {
    confirm_dialog(
        heading,
        body,
        verb,
        adw::ResponseAppearance::Destructive,
        on_yes,
    )
    .present(Some(parent));
}

pub(crate) fn ask(
    parent: &impl IsA<gtk::Widget>,
    heading: &str,
    body: &str,
    verb: &str,
    on_yes: impl FnOnce() + 'static,
) {
    let dialog = confirm_dialog(
        heading,
        body,
        verb,
        adw::ResponseAppearance::Suggested,
        on_yes,
    );
    dialog.set_default_response(Some("confirm"));
    dialog.present(Some(parent));
}

pub(crate) fn refocus(widget: &impl IsA<gtk::Widget>) {
    if widget.root().is_some_and(|root| root.focus().is_none()) {
        widget.grab_focus();
    }
}

const SECRET_ON_CLIPBOARD: u32 = 60;

pub(crate) fn copy_secret(widget: &impl IsA<gtk::Widget>, secret: &str) {
    let clipboard = widget.as_ref().clipboard();
    clipboard.set_text(secret);
    // Breve's own clipboard content. A later copy in Breve has a different one.
    let set = clipboard.content();
    let secret = secret.to_owned();
    glib::timeout_add_seconds_local_once(SECRET_ON_CLIPBOARD, move || {
        glib::spawn_future_local(async move {
            let current = clipboard.read_text_future().await;
            let text = current.as_ref().map(|text| text.as_deref()).map_err(|_| ());
            let ours = set.is_some() && clipboard.content() == set;
            if still_the_secret(text, ours, &secret) {
                clipboard.set_text("");
            }
        });
    });
}

// A failed read still clears while the clipboard holds what Breve set.
fn still_the_secret(current: Result<Option<&str>, ()>, ours: bool, secret: &str) -> bool {
    match current {
        Ok(text) => text == Some(secret),
        Err(()) => ours,
    }
}

fn closes_the_window(keyval: gdk::Key, state: gdk::ModifierType) -> bool {
    keyval.to_lower() == gdk::Key::w
        && state.contains(gdk::ModifierType::CONTROL_MASK)
        && !state.contains(gdk::ModifierType::ALT_MASK)
        && !state.contains(gdk::ModifierType::SUPER_MASK)
}

fn close_on_key(
    window: &impl IsA<gtk::Window>,
    phase: gtk::PropagationPhase,
    closes: fn(gdk::Key, gdk::ModifierType) -> bool,
) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(phase);
    keys.connect_key_pressed(glib::clone!(
        #[weak(rename_to = window)]
        window.as_ref(),
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, keyval, _, state| {
            if closes(keyval, state) {
                window.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
    ));
    window.as_ref().add_controller(keys);
}

pub(crate) fn close_on_ctrl_w(window: &impl IsA<gtk::Window>) {
    close_on_key(window, gtk::PropagationPhase::Capture, closes_the_window);
}

fn dismisses_the_window(keyval: gdk::Key, state: gdk::ModifierType) -> bool {
    keyval == gdk::Key::Escape
        && !state.contains(gdk::ModifierType::CONTROL_MASK)
        && !state.contains(gdk::ModifierType::ALT_MASK)
        && !state.contains(gdk::ModifierType::SUPER_MASK)
}

/// A plain `Adw.Window` doesn't bind Escape. The controller bubbles, so a popover, search bar or
/// dialog gets Escape first.
pub(crate) fn close_on_escape(window: &impl IsA<gtk::Window>) {
    close_on_key(window, gtk::PropagationPhase::Bubble, dismisses_the_window);
}

pub(crate) fn activates_the_control(keyval: gdk::Key) -> bool {
    matches!(
        keyval,
        gdk::Key::Return | gdk::Key::space | gdk::Key::KP_Enter
    )
}

/// Call before the widget enters a rooted parent; GTK won't change the role once the accessible
/// context is realized.
pub(crate) fn make_activatable(
    widget: &impl IsA<gtk::Widget>,
    label: &str,
    action: impl Fn() + 'static,
) {
    let widget = widget.as_ref();
    let action = std::rc::Rc::new(action);
    widget.set_focusable(true);
    widget.set_cursor_from_name(Some("pointer"));
    widget.set_accessible_role(gtk::AccessibleRole::Button);
    widget.update_property(&[gtk::accessible::Property::Label(label)]);

    let click = gtk::GestureClick::new();
    click.connect_released({
        let action = action.clone();
        move |_, _, _, _| action()
    });
    widget.add_controller(click);

    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, keyval, _, _| {
        if activates_the_control(keyval) {
            action();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    widget.add_controller(keys);
}

pub(crate) fn descendant<T: IsA<gtk::Widget>>(widget: &gtk::Widget) -> Option<T> {
    if let Some(found) = widget.downcast_ref::<T>() {
        return Some(found.clone());
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(found) = descendant::<T>(&current) {
            return Some(found);
        }
        child = current.next_sibling();
    }
    None
}

/// A toast title reads Pango markup by default, and a message can hold a display name or a server's
/// words.
pub(crate) fn plain_toast(message: &str) -> adw::Toast {
    adw::Toast::builder()
        .title(message)
        .use_markup(false)
        .build()
}

pub(crate) fn toast_near(widget: &impl IsA<gtk::Widget>, message: &str) {
    if let Some(overlay) = toast_overlay_near(widget) {
        overlay.add_toast(plain_toast(message));
    } else {
        // The message can contain a display name, and logs must not contain one.
        tracing::debug!("no toast overlay for message");
    }
}

pub(crate) fn toast_overlay_near(widget: &impl IsA<gtk::Widget>) -> Option<adw::ToastOverlay> {
    let widget = widget.as_ref();
    // An `Adw.Dialog` keeps its child out of the widget tree until presented, so the walk starts at
    // `child()`.
    let in_dialog = widget
        .downcast_ref::<adw::Dialog>()
        .and_then(adw::prelude::AdwDialogExt::child)
        .and_then(|child| descendant::<adw::ToastOverlay>(&child));
    in_dialog.or_else(|| {
        widget
            .ancestor(adw::ToastOverlay::static_type())
            .and_downcast::<adw::ToastOverlay>()
            .or_else(|| descendant::<adw::ToastOverlay>(widget))
    })
}

pub(crate) const PROSE: gtk::InputHints = gtk::InputHints::SPELLCHECK
    .union(gtk::InputHints::WORD_COMPLETION)
    .union(gtk::InputHints::UPPERCASE_SENTENCES);

pub(crate) const IDENTIFIER: gtk::InputHints =
    gtk::InputHints::NO_SPELLCHECK.union(gtk::InputHints::LOWERCASE);

/// Call it from `dispose`: GTK must not finalize a widget that holds a child popover.
pub(crate) fn unparent_popovers(widget: &impl IsA<gtk::Widget>) {
    let mut child = widget.as_ref().first_child();
    while let Some(current) = child {
        child = current.next_sibling();
        if current.is::<gtk::Popover>() {
            current.unparent();
        }
    }
}

/// GTK emits `closed` before it activates the menu item, so an unparent there would cut the item
/// off from the parent's actions.
pub(crate) fn unparent_when_closed(popover: &impl IsA<gtk::Popover>) {
    let popover = popover.as_ref();
    if let Some(parent) = popover.parent() {
        let weak = popover.downgrade();
        let id = parent.connect_destroy(move |parent| {
            let popover = weak.upgrade();
            if let Some(popover) = popover.filter(|p| p.parent().as_ref() == Some(parent)) {
                popover.unparent();
            }
        });
        let guard = std::cell::RefCell::new(Some((parent.downgrade(), id)));
        popover.connect_parent_notify(move |popover| {
            if popover.parent().is_some() {
                return;
            }
            if let Some((parent, id)) = guard.take() {
                if let Some(parent) = parent.upgrade() {
                    parent.disconnect(id);
                }
            }
        });
    }
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || {
            if popover.parent().is_some() {
                popover.unparent();
            }
        });
    });
}

#[cfg(test)]
mod tests;
