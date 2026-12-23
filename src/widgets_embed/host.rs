use gettextrs::gettext;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use url::Url;
use webkit6::prelude::*;

use super::bridge::{Bridge, Who};
use super::registry::{stop_each, HostKey, Hosted, Registry};
use crate::matrix::RoomWidget;

thread_local! {
    static HOSTS: RefCell<Registry<WidgetHost>> = RefCell::default();
}

pub(crate) struct WidgetHost {
    key: HostKey,
    view: webkit6::WebView,
    bridge: Option<Rc<RefCell<Bridge>>>,
    title: String,
    page_host: String,
    stopped: Cell<bool>,
}

impl Hosted for WidgetHost {
    fn key(&self) -> &HostKey {
        &self.key
    }

    fn stop(&self) {
        if self.stopped.replace(true) {
            return;
        }
        if let Some(bridge) = &self.bridge {
            bridge.borrow_mut().stop();
        }
        detach(&self.view);
        self.view.try_close();
    }
}

impl WidgetHost {
    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    pub(crate) fn page_host(&self) -> &str {
        &self.page_host
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.stopped.get()
    }

    pub(crate) fn show_in(&self, slot: &adw::Bin) {
        if self.view.parent().as_ref() == Some(slot.upcast_ref()) {
            return;
        }
        detach(&self.view);
        slot.set_child(Some(&self.view));
    }

    pub(crate) fn set_sticker_sink(&self, sink: super::bridge::StickerSink) {
        if let Some(bridge) = &self.bridge {
            bridge.borrow_mut().set_sticker_sink(sink);
        }
    }

    pub(crate) fn asks(&self) -> bool {
        self.bridge
            .as_ref()
            .is_some_and(|bridge| bridge.borrow().questions().any_open())
    }

    pub(crate) fn is_in(&self, slot: &adw::Bin) -> bool {
        self.view.parent().as_ref() == Some(slot.upcast_ref())
    }
}

pub(crate) fn end(host: &Rc<WidgetHost>) {
    HOSTS.with(|hosts| hosts.borrow_mut().forget(host));
    host.stop();
}

fn detach(view: &webkit6::WebView) {
    let Some(parent) = view.parent() else {
        return;
    };
    if let Some(bin) = parent.downcast_ref::<adw::Bin>() {
        bin.set_child(None::<&gtk::Widget>);
    } else {
        view.unparent();
    }
}

pub(super) fn stop_all() {
    // Taken out of the borrow, as a stop runs handlers that can read the registry.
    let taken = HOSTS.with(|hosts| hosts.borrow_mut().take_where(|_| true));
    stop_each(taken);
}

pub(super) fn stop_account(user_id: &str) {
    let taken = HOSTS.with(|hosts| hosts.borrow_mut().take_where(|key| key.account == user_id));
    stop_each(taken);
}

fn register(host: &Rc<WidgetHost>) {
    let replaced = HOSTS.with(|hosts| hosts.borrow_mut().add(host));
    stop_each(replaced);
}

fn account_of(room: &matrix_sdk::Room) -> String {
    room.client()
        .user_id()
        .map(ToString::to_string)
        .unwrap_or_default()
}

fn key_of(room: &matrix_sdk::Room, widget: &RoomWidget, of_account: bool) -> HostKey {
    HostKey::for_widget(
        &account_of(room),
        room.room_id().as_str(),
        &widget.state_key,
        of_account,
    )
}

pub(crate) fn live_host(room: &matrix_sdk::Room, widget: &RoomWidget) -> Option<Rc<WidgetHost>> {
    let key = key_of(room, widget, false);
    HOSTS.with(|hosts| hosts.borrow_mut().find(&key))
}

pub(crate) fn widget_host(
    parent: &impl IsA<gtk::Widget>,
    room: &matrix_sdk::Room,
    widget: &RoomWidget,
    url: &Url,
) -> Option<Rc<WidgetHost>> {
    host_of(parent, room, widget, url, false)
}

pub(crate) fn account_widget_host(
    parent: &impl IsA<gtk::Widget>,
    room: &matrix_sdk::Room,
    widget: &RoomWidget,
    url: &Url,
) -> Option<Rc<WidgetHost>> {
    host_of(parent, room, widget, url, true)
}

fn host_of(
    parent: &impl IsA<gtk::Widget>,
    room: &matrix_sdk::Room,
    widget: &RoomWidget,
    url: &Url,
    of_account: bool,
) -> Option<Rc<WidgetHost>> {
    let key = key_of(room, widget, of_account);
    if let Some(live) = HOSTS.with(|hosts| hosts.borrow_mut().find(&key)) {
        return Some(live);
    }
    let wait = super::protocol::waits_for_content_loaded(&widget.data);
    let keys = super::consent::memory::keys_of(room, widget, of_account);
    let who = Who {
        name: widget.title.clone().unwrap_or_else(|| widget.name.clone()),
        key: keys.grant_key,
        sticker_key: keys.sticker_key,
        personal: crate::matrix::placeholders_in(&widget.url)
            .iter()
            .any(|p| p.tier == crate::matrix::Tier::Personal),
    };
    let bridge = Bridge::new(room.clone(), &widget.state_key, url, wait, who);
    let (Some(bridge), Some(pattern)) = (bridge, super::protocol::origin_pattern(url)) else {
        crate::support::widgets::toast_near(parent, &gettext("This widget's address isn't valid."));
        return None;
    };
    let bridge = Rc::new(RefCell::new(bridge));
    // A URL with the manager token stays out of the account's disk cache.
    let token = url.query_pairs().any(|(key, _)| key == "scalar_token");
    let session = match super::session::store_for(token) {
        super::session::Store::Nothing => crate::support::net::ephemeral_web_session(),
        super::session::Store::Account => super::window::session_for(&account_of(room)),
    };
    let view = super::window::widget_view(&session, url, Some((&pattern, &bridge)));
    let host = Rc::new(WidgetHost {
        key,
        view,
        bridge: Some(bridge),
        title: widget.title.clone().unwrap_or_else(|| widget.name.clone()),
        page_host: url.host_str().unwrap_or_default().to_owned(),
        stopped: Cell::new(false),
    });
    register(&host);
    tracing::debug!(kind = ?widget.kind(), "widget opened in Breve");
    Some(host)
}

pub(crate) fn page_host(account: &str, name: &str, url: &Url, title: &str) -> Rc<WidgetHost> {
    let key = HostKey::new(account, "", name);
    if let Some(live) = HOSTS.with(|hosts| hosts.borrow_mut().find(&key)) {
        end(&live);
    }
    let session = match super::session::store_for(true) {
        super::session::Store::Nothing => crate::support::net::ephemeral_web_session(),
        super::session::Store::Account => super::window::session_for(account),
    };
    let view = super::window::widget_view(&session, url, None);
    let host = Rc::new(WidgetHost {
        key,
        view,
        bridge: None,
        title: title.to_owned(),
        page_host: url.host_str().unwrap_or_default().to_owned(),
        stopped: Cell::new(false),
    });
    register(&host);
    host
}
