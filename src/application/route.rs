use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;
use matrix_sdk::ruma::{
    OwnedRoomAliasId, OwnedRoomOrAliasId, OwnedServerName, OwnedUserId, RoomId,
};
use matrix_sdk::Client;

use super::MatrixClientApplication;
use crate::domain::join_route::Route;
use crate::domain::matrix_uri::Target;

static PENDING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn queue(uri: String) {
    hold(uri);
    glib::idle_add_once(|| {
        if let Some(app) = crate::application::instance() {
            app.drain_pending_uris();
        }
    });
}

fn hold(uri: String) {
    if let Ok(mut pending) = PENDING.lock() {
        // Holds at most 8 URLs.
        if pending.len() < 8 {
            pending.push(uri);
        }
    }
}

fn taken() -> Vec<String> {
    PENDING
        .lock()
        .map(|mut pending| std::mem::take(&mut *pending))
        .unwrap_or_default()
}

pub(crate) fn open_matrix_uri(uri: &str) {
    if let Some(app) = crate::application::instance() {
        app.route_uri(uri);
    }
}

pub(crate) fn join_room_or_alias(target: &OwnedRoomOrAliasId, via: Vec<OwnedServerName>) {
    let Some(app) = crate::application::instance() else {
        return;
    };
    let Some(client) = app.imp().session.borrow().clone() else {
        return;
    };
    app.route_join(&client, target, via);
}

// Use for links another user wrote.
fn open_link_from(widget: &impl IsA<gtk::Widget>, uri: &str) {
    if crate::domain::matrix_uri::parse(uri).is_some() {
        open_matrix_uri(uri);
    } else {
        crate::support::uri::open_link_from(widget, uri);
    }
}

/// GTK's default link handler opens any scheme without asking.
pub(crate) fn route_label_links(label: &gtk::Label) {
    label.connect_activate_link(|label, uri| {
        open_link_from(label, uri);
        glib::Propagation::Stop
    });
}

impl MatrixClientApplication {
    pub(crate) fn route_uri(&self, uri: &str) {
        let Some(target) = crate::domain::matrix_uri::parse(uri) else {
            tracing::warn!("address names nothing Breve can open");
            if let Some(window) = self.roster_window() {
                window.toast(&gettext("Couldn't open that address."));
            }
            return;
        };
        let Some(client) = self.imp().session.borrow().clone() else {
            tracing::info!("address arrived before session; queued until session starts");
            queue(uri.to_owned());
            return;
        };
        let via = crate::domain::matrix_uri::join_target(uri)
            .map(|(_, via)| via)
            .unwrap_or_default();
        match target {
            Target::Room(id) => self.route_room(&client, &id, via, None),
            Target::Event(id, event) => self.route_room(&client, &id, via, Some(event.as_str())),
            Target::Alias(alias) => self.route_alias(&client, &alias, via),
            Target::User(user) => self.route_user(&client, &user),
        }
    }

    fn route_join(&self, client: &Client, target: &OwnedRoomOrAliasId, via: Vec<OwnedServerName>) {
        if let Ok(id) = RoomId::parse(target.as_str()) {
            self.route_room(client, &id, via, None);
        } else if let Ok(alias) = OwnedRoomAliasId::try_from(target.as_str()) {
            self.route_alias(client, &alias, via);
        }
    }

    fn route_room(
        &self,
        client: &Client,
        id: &RoomId,
        via: Vec<OwnedServerName>,
        event: Option<&str>,
    ) {
        let held = client
            .get_room(id)
            .map(|room| super::invite::membership_of(room.state()));
        match crate::domain::join_route::route(held) {
            Route::Open => {
                tracing::info!(
                    room = crate::logging::scoped(id),
                    "opening room from address"
                );
                match event {
                    Some(event) => self.open_message(id.as_str(), event),
                    None => {
                        self.open_room_now(id);
                    }
                }
            }
            Route::Sheet => {
                tracing::info!("address names room not in account");
                self.offer_to_join(id.to_owned().into(), via);
            }
        }
    }

    // Resolve the alias through the homeserver's directory, never by trusting a room that claims
    // it.
    fn route_alias(&self, client: &Client, alias: &OwnedRoomAliasId, via: Vec<OwnedServerName>) {
        let (client, lookup) = (client.clone(), alias.clone());
        let alias = alias.clone();
        let stamp = crate::support::generation::start_open();
        crate::support::widgets::on_tokio_ok(
            self,
            async move { crate::matrix::alias_opens(&client, &lookup).await },
            move |app, opens| {
                app.alias_resolved(opens, alias, via, stamp);
            },
        );
    }

    pub(super) fn alias_resolved(
        &self,
        opens: crate::matrix::AliasOpens,
        alias: OwnedRoomAliasId,
        via: Vec<OwnedServerName>,
        stamp: u64,
    ) -> bool {
        if !crate::support::generation::is_latest_open(stamp) {
            return false;
        }
        match opens {
            crate::matrix::AliasOpens::Room(room_id) => {
                tracing::info!("address resolves to room in account");
                self.open_room_now(&room_id);
            }
            crate::matrix::AliasOpens::Join => {
                tracing::info!("address names room not in account");
                self.offer_to_join(alias.into(), via);
            }
        }
        true
    }

    fn route_user(&self, client: &Client, user: &OwnedUserId) {
        if let Some(room) = client.get_dm_room(user) {
            self.open_room_now(room.room_id());
            return;
        }
        let Some(window) = self.roster_window() else {
            return;
        };
        crate::new_conversation::present_new_dm(&window, client.clone(), user.as_str());
    }

    // The sheet comes first as other members see the join. The real target must show whatever
    // the link text says.
    fn offer_to_join(&self, target: OwnedRoomOrAliasId, via: Vec<OwnedServerName>) {
        let Some(client) = self.imp().session.borrow().clone() else {
            return;
        };
        let Some(anchor) = self
            .active_window()
            .or_else(|| self.roster_window().map(Cast::upcast))
        else {
            return;
        };
        let (to, through) = (target.clone(), via.clone());
        if crate::support::parent_prompt::refuses(
            Some(anchor.upcast_ref()),
            crate::domain::parental::Limit::Joining,
            weak!(self as app, move || app.offer_to_join(to, through)),
        ) {
            return;
        }
        let sheet = crate::dialogs::join_sheet::Target {
            room_or_alias_id: target.clone(),
            via: via.clone(),
            name: target.to_string(),
            ask: false,
        };
        let held = client.clone();
        crate::dialogs::join_sheet::present(
            &anchor,
            client,
            sheet,
            weak!(self as app, move |choices| app.join_from_sheet(
                held.clone(),
                target.clone(),
                via.clone(),
                choices
            )),
        );
    }

    // The join finishes later, but the open stamp is taken now.
    fn join_from_sheet(
        &self,
        client: Client,
        target: OwnedRoomOrAliasId,
        via: Vec<OwnedServerName>,
        choices: crate::dialogs::join_sheet::Choices,
    ) {
        if choices.ask {
            self.ask_from_sheet(client, target, via, choices);
            return;
        }
        let stamp = crate::support::generation::start_open();
        let session = crate::matrix::current_session_generation();
        let held = client.clone();
        let (room, servers) = (target.clone(), via.clone());
        crate::support::widgets::on_tokio_ok(
            self,
            async move { crate::matrix::join_public_room(&client, &target, &via).await },
            move |app, joined| match joined {
                // The choices and the toast belong to the account that joined.
                _ if !crate::matrix::session_is(session) => {}
                Ok(room_id) => {
                    if let Some(room) = held.get_room(&room_id) {
                        crate::dialogs::join_sheet::apply_after_join(room, &choices);
                    }
                    app.open_room_after(&room_id, stamp, None);
                }
                Err(error) => {
                    tracing::warn!(%error, "joining from address failed");
                    let request =
                        weak!(app, move |choices: &crate::dialogs::join_sheet::Choices| {
                            if crate::matrix::session_is(session) {
                                app.ask_from_sheet(
                                    held.clone(),
                                    room.clone(),
                                    servers.clone(),
                                    choices.clone(),
                                );
                            }
                        });
                    if !crate::dialogs::join_sheet::offer_request(
                        app.active_window().as_ref(),
                        choices,
                        error.join_failure(),
                        request,
                    ) {
                        crate::support::toast::toast_in_active_window(&error.join_words());
                    }
                }
            },
        );
    }

    fn ask_from_sheet(
        &self,
        client: Client,
        target: OwnedRoomOrAliasId,
        via: Vec<OwnedServerName>,
        choices: crate::dialogs::join_sheet::Choices,
    ) {
        let reason = choices.reason.clone();
        let session = crate::matrix::current_session_generation();
        crate::support::widgets::on_tokio_ok(
            self,
            async move { crate::matrix::knock_public_room(&client, &target, via, reason).await },
            move |_, sent| match sent {
                _ if !crate::matrix::session_is(session) => {}
                Ok(room_id) => {
                    crate::dialogs::join_sheet::apply_after_ask(room_id.as_str(), &choices);
                    crate::support::toast::toast_in_active_window(&gettext(
                        "Request to join sent.",
                    ));
                }
                Err(error) => {
                    tracing::warn!(%error, "asking to join from address failed");
                    crate::support::toast::toast_in_active_window(&error.join_words());
                }
            },
        );
    }

    pub(crate) fn drain_pending_uris(&self) {
        if self.imp().session.borrow().is_none() {
            return;
        }
        for uri in taken() {
            self.route_uri(&uri);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{hold, taken};

    #[test]
    fn queue_returns_held_then_empties() {
        let _ = taken();
        hold("matrix:r/one:example.org".to_owned());
        hold("matrix:r/two:example.org".to_owned());
        assert_eq!(
            taken(),
            ["matrix:r/one:example.org", "matrix:r/two:example.org"]
        );
        assert!(taken().is_empty());
    }

    #[test]
    fn queue_stops_at_limit() {
        let _ = taken();
        for index in 0..40 {
            hold(format!("matrix:r/room{index}:example.org"));
        }
        assert_eq!(taken().len(), 8);
    }
}
