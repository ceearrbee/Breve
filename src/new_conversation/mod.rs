mod new_room;
mod new_room_rows;
mod pickers;
mod profile;
mod search;
mod search_rows;
mod user_messages;
mod user_search;

pub(crate) use new_room::present_new_room;
pub(crate) use pickers::{
    present_all_threads, present_invite_to_room, present_member_picker, present_space_picker,
};
pub(crate) use profile::present_profile;
pub(crate) use search::{present_search, present_search_for};
pub(crate) use search_rows::{HitAction, OnHit};
pub(crate) use user_messages::{present_user_messages, OnOpen};
pub(crate) use user_search::present_new_dm;

use adw::prelude::*;
use gettextrs::gettext;
use matrix_sdk::Client;

pub(crate) fn has_dm(client: &Client, user_id: &str) -> bool {
    matrix_sdk::ruma::UserId::parse(user_id).is_ok_and(|user| client.get_dm_room(&user).is_some())
}

pub(crate) fn refuses_message(
    widget: Option<&gtk::Widget>,
    client: &Client,
    user_id: &str,
    again: impl FnOnce() + 'static,
) -> bool {
    let limit = crate::domain::parental::Limit::NewConversations;
    !has_dm(client, user_id) && crate::support::parent_prompt::refuses(widget, limit, again)
}

pub(crate) fn present_new_space(parent: &impl IsA<gtk::Widget>, client: Client) {
    let (again, held) = (parent.clone(), client.clone());
    if crate::support::parent_prompt::refuses(
        Some(parent.upcast_ref()),
        crate::domain::parental::Limit::NewConversations,
        move || present_new_space(&again, held),
    ) {
        return;
    }
    new_space_form(client, None).0.present(Some(parent));
}

pub(crate) fn present_new_sub_space(
    parent: &impl IsA<gtk::Widget>,
    client: Client,
    space: matrix_sdk::ruma::OwnedRoomId,
) {
    let anchor = parent.clone();
    crate::support::parent_prompt::when_allowed(
        parent.upcast_ref(),
        crate::domain::parental::Limit::NewConversations,
        move || new_space_form(client, Some(space)).0.present(Some(&anchor)),
    );
}

fn new_space_form(
    client: Client,
    in_space: Option<matrix_sdk::ruma::OwnedRoomId>,
) -> (adw::Dialog, adw::EntryRow, gtk::Button) {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder()
        .description(gettext(
            "A space groups rooms together. Add rooms to it after creating it.",
        ))
        .build();

    let name_row = adw::EntryRow::builder().title(gettext("Name")).build();
    let topic_row = adw::EntryRow::builder()
        .title(gettext("Description"))
        .input_hints(crate::support::widgets::PROSE)
        .build();
    let public_row = adw::SwitchRow::builder()
        .title(gettext("Public"))
        .subtitle(gettext("Anyone can find this space in the room directory"))
        .build();
    let server = client
        .user_id()
        .map(|user| user.server_name().to_string())
        .unwrap_or_default();
    let address = std::rc::Rc::new(new_room_rows::AliasRow::new(&server));
    group.add(&name_row);
    group.add(&topic_row);
    group.add(&public_row);
    group.add(&address.row);

    page.add(&group);
    let form = action_form(&gettext("New Space"), &gettext("_Create"), &page);
    let (window, create) = (form.dialog, form.action);
    new_room::connect_form_rules(&name_row, &public_row, None, &address, &create);
    create.connect_clicked(glib::clone!(
        #[weak]
        window,
        #[weak]
        name_row,
        #[weak]
        topic_row,
        #[weak]
        public_row,
        #[weak]
        page,
        #[strong]
        address,
        move |button| {
            let (name, topic) = (name_row.text().to_string(), topic_row.text().to_string());
            let public = public_row.is_active();
            let address = address.alias_localpart(public);
            // Disabled so a second click can't create a second space. The new stamp also
            // invalidates pending hit lookups.
            let stamp = crate::support::generation::start_open();
            let (form, button) = (page, button.clone());
            form.set_sensitive(false);
            button.set_sensitive(false);
            let (client, in_space) = (client.clone(), in_space.clone());
            let work = crate::support::runtime::spawn_tokio_try(async move {
                let made = crate::matrix::create_space(&client, &name, &topic, public, &address)
                    .await
                    .map(|room| room.room_id().to_owned())?;
                if let Some(space) = in_space {
                    if let Err(error) =
                        crate::matrix::add_room_to_space(&client, &space, &made).await
                    {
                        tracing::warn!(%error, "failed to add new space to parent space");
                        return Ok((made, false));
                    }
                }
                Ok((made, true))
            });
            // Strong references: the space exists even if the user closed the form, and it still
            // opens.
            glib::spawn_future_local(async move {
                let result = work.await;
                form.set_sensitive(true);
                button.set_sensitive(true);
                if let Ok((_, false)) = &result {
                    crate::support::toast::toast_in_active_window(&gettext(
                        "Created the space, but couldn't add it to the parent space.",
                    ));
                }
                show_space_result(&window, result.map(|(made, _)| made), stamp);
            });
        }
    ));
    (window, name_row, create)
}

fn show_space_result(
    window: &adw::Dialog,
    result: Result<matrix_sdk::ruma::OwnedRoomId, crate::matrix::CreateError>,
    stamp: u64,
) {
    match result {
        Ok(room_id) => {
            open_created(&room_id, stamp);
            window.close();
        }
        Err(crate::matrix::CreateError::AddressTaken) => {
            crate::support::widgets::toast_near(
                window,
                &gettext("Another room already has this address. Enter a different address."),
            );
        }
        Err(error) => {
            tracing::warn!(%error, "failed to create space");
            crate::support::widgets::toast_near(window, &gettext("Couldn't create the space"));
        }
    }
}

// Goes through the application action, so it works after the form closes.
fn open_created(room_id: &matrix_sdk::ruma::RoomId, stamp: u64) {
    if let Some(app) = gtk::gio::Application::default() {
        app.activate_action(
            "open-new-room",
            Some(&(room_id.as_str().to_owned(), stamp).to_variant()),
        );
    }
}

// `AdwActionRow`s sit in the group's internal list box, so remove each through the group.
fn clear_action_rows(group: &adw::PreferencesGroup) {
    fn collect(widget: &gtk::Widget, out: &mut Vec<adw::ActionRow>) {
        let mut child = widget.first_child();
        while let Some(current) = child {
            if let Some(row) = current.downcast_ref::<adw::ActionRow>() {
                out.push(row.clone());
            } else {
                collect(&current, out);
            }
            child = current.next_sibling();
        }
    }
    let mut rows = Vec::new();
    collect(group.upcast_ref::<gtk::Widget>(), &mut rows);
    for row in rows {
        group.remove(&row);
    }
}

pub(crate) fn form_window(title: &str) -> adw::Dialog {
    let dialog = adw::Dialog::builder()
        .title(title)
        .content_width(crate::support::dialog::FORM_WIDTH)
        .content_height(480)
        .build();
    crate::support::dialog::close_on_ctrl_w(&dialog);
    dialog
}

pub(crate) fn action_form(
    title: &str,
    action: &str,
    page: &adw::PreferencesPage,
) -> crate::support::dialog::Form {
    let form = crate::support::dialog::Form::new(title, "", action);
    form.dialog.set_content_height(480);
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(page));
    form.set_body(&toasts);
    form
}

pub(crate) fn set_page(dialog: &adw::Dialog, page: &impl IsA<gtk::Widget>) {
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(page));
    toolbar.set_content(Some(&toasts));
    dialog.set_child(Some(&toolbar));
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Arc;

    use matrix_sdk::test_utils::mocks::MatrixMockServer;

    use super::*;

    fn homeserver() -> (Arc<MatrixMockServer>, Client) {
        let context = glib::MainContext::new();
        let (server, client) = context.block_on(crate::test_support::on_runtime(async {
            let server = MatrixMockServer::new().await;
            server.mock_create_room().ok().mount().await;
            let client = server.client_builder().build().await;
            (Arc::new(server), client)
        }));
        (server, client)
    }

    fn rooms_made(server: &Arc<MatrixMockServer>) -> usize {
        let server = Arc::clone(server);
        let context = glib::MainContext::new();
        context.block_on(crate::test_support::on_runtime(async move {
            let requests = server.server().received_requests().await;
            requests
                .unwrap_or_default()
                .iter()
                .filter(|request| request.url.path().ends_with("/createRoom"))
                .count()
        }))
    }

    #[test]
    fn space_needs_name() {
        skip_without_gtk!();
        let (_server, client) = homeserver();
        let (_window, name, create) = new_space_form(client, None);
        assert!(!create.is_sensitive());
        name.set_text("   ");
        assert!(!create.is_sensitive());
        name.set_text("Book Club");
        assert!(create.is_sensitive());
        name.set_text("");
        assert!(!create.is_sensitive());
    }

    fn all_of<T: IsA<gtk::Widget>>(widget: &gtk::Widget, out: &mut Vec<T>) {
        if let Some(found) = widget.downcast_ref::<T>() {
            out.push(found.clone());
        }
        let mut child = widget.first_child();
        while let Some(next) = child {
            all_of(&next, out);
            child = next.next_sibling();
        }
    }

    #[test]
    fn public_space_needs_valid_address() {
        skip_without_gtk!();
        let (_server, client) = homeserver();
        let host = adw::Window::new();
        host.present();
        let (window, name, create) = new_space_form(client, None);
        window.present(Some(&host));
        let (mut rows, mut switches) = (Vec::<adw::EntryRow>::new(), Vec::new());
        all_of(window.upcast_ref(), &mut rows);
        all_of::<adw::SwitchRow>(window.upcast_ref(), &mut switches);
        let public = switches.first().expect("the public switch").clone();
        let address = rows.last().expect("the address row").clone();
        name.set_text("Book Club");
        assert!(!address.is_visible());
        public.set_active(true);
        assert!(address.is_visible());
        assert_eq!(address.text(), "book-club");
        address.set_text("book club");
        assert!(!create.is_sensitive());
        address.set_text("books");
        assert!(create.is_sensitive());
        host.destroy();
    }

    #[test]
    fn sub_space_and_verify_need_parent() {
        skip_without_gtk!();
        let (_server, client) = homeserver();
        let host = adw::Window::new();
        host.present();
        let space = matrix_sdk::ruma::owned_room_id!("!space:example.org");
        let bob = matrix_sdk::ruma::user_id!("@bob:example.org");
        let open_space = || present_new_sub_space(&host, client.clone(), space.clone());
        let verify = || {
            crate::dialogs::verification::confirm_user_verification(&host, &client, bob, || {});
        };
        crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        crate::support::parent_lock::lock();
        open_space();
        assert!(host.visible_dialog().is_none(), "new space refused");
        verify();
        assert!(host.visible_dialog().is_none(), "new contact refused");
        crate::support::parent_lock::hold(None);
        for open in [&open_space as &dyn Fn(), &verify] {
            open();
            let dialog = host.visible_dialog().expect("opens without the limit");
            dialog.force_close();
            assert!(crate::test_support::pump_until(|| host
                .visible_dialog()
                .is_none()));
        }
        host.destroy();
    }

    #[test]
    fn enter_click_create_one_space() {
        skip_without_gtk!();
        let (server, client) = homeserver();
        let host = adw::Window::new();
        host.present();
        let (window, name, create) = new_space_form(client, None);
        window.present(Some(&host));
        let closed = Rc::new(Cell::new(false));
        let seen = closed.clone();
        window.connect_closed(move |_| seen.set(true));
        name.set_text("Book Club");
        name.emit_by_name::<()>("entry-activated", &[]);
        assert!(!create.is_sensitive());
        name.emit_by_name::<()>("entry-activated", &[]);
        assert!(crate::test_support::pump_until(|| closed.get()));
        assert_eq!(rooms_made(&server), 1);
        host.destroy();
    }

    #[matrix_sdk_test::async_test]
    async fn test_held_dm_opens_under_limit() {
        use matrix_sdk::ruma::{room_id, user_id};
        let (server, client) = crate::test_support::mock_client().await;
        let (bob, dm) = (user_id!("@bob:localhost"), room_id!("!dm:localhost"));
        let f = matrix_sdk_test::event_factory::EventFactory::new().sender(bob);
        server
            .mock_sync()
            .ok_and_run(&client, |builder| {
                builder
                    .add_joined_room(
                        matrix_sdk_test::JoinedRoomBuilder::new(dm).add_state_event(f.member(bob)),
                    )
                    .add_global_account_data(f.direct().add_user(bob.to_owned(), dm));
            })
            .await;
        crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        crate::support::parent_lock::lock();
        assert!(!refuses_message(None, &client, bob.as_str(), || {}));
        assert!(!has_dm(&client, "@carol:localhost"), "new one refused");
        assert!(!has_dm(&client, "bob"), "a bad ID holds none");
        crate::support::parent_lock::hold(None);
    }
}
