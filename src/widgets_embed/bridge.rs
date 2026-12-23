use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use matrix_sdk::widget::{
    Capabilities, CapabilitiesProvider, WidgetDriver, WidgetDriverHandle, WidgetSettings,
};
use url::Url;
use webkit6::prelude::*;

use super::protocol;

type Ask = (Vec<String>, tokio::sync::oneshot::Sender<Vec<String>>);

struct Consent {
    asks: tokio::sync::mpsc::UnboundedSender<Ask>,
}

impl CapabilitiesProvider for Consent {
    async fn acquire_capabilities(&self, asked: Capabilities) -> Capabilities {
        let strings: Vec<String> = serde_json::to_value(&asked)
            .ok()
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        let (reply, answer) = tokio::sync::oneshot::channel();
        if self.asks.send((strings, reply)).is_err() {
            return Capabilities::default();
        }
        let granted = answer.await.unwrap_or_default();
        serde_json::from_value(serde_json::Value::from(granted)).unwrap_or_default()
    }
}

pub(crate) type StickerSink = Rc<dyn Fn(protocol::Picked)>;

/// A surface that would end the view waits until the open questions are answered.
#[derive(Clone, Default)]
pub(super) struct Questions(Rc<Cell<u32>>);

impl Questions {
    pub(super) fn any_open(&self) -> bool {
        self.0.get() > 0
    }

    fn asking(&self) -> Asking {
        Asking::new(Rc::clone(&self.0))
    }
}

struct Asking(Rc<Cell<u32>>);

impl Asking {
    fn new(count: Rc<Cell<u32>>) -> Self {
        count.set(count.get() + 1);
        Self(count)
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        self.0.set(self.0.get().saturating_sub(1));
    }
}

pub(super) struct Who {
    pub(super) name: String,
    pub(super) key: String,
    pub(super) sticker_key: String,
    pub(super) personal: bool,
}

pub(super) struct Bridge {
    room: matrix_sdk::Room,
    settings: WidgetSettings,
    widget: Url,
    who: Rc<Who>,
    open: Questions,
    run: Option<Run>,
    stickers: Option<StickerSink>,
}

// Dropping it stops the driver and the pump, which keeps later messages from the old driver away
// from the page.
struct Run {
    handle: Arc<WidgetDriverHandle>,
    driver: Option<WidgetDriver>,
    tasks: Vec<tokio::task::AbortHandle>,
    // One question at a time. Dropping these aborts each, closes its dialog and keeps no old
    // answer.
    questions: RefCell<Option<glib::JoinHandle<()>>>,
    identity: RefCell<Option<glib::JoinHandle<()>>>,
    sticker: RefCell<Option<glib::JoinHandle<()>>>,
    alive: Rc<Cell<bool>>,
    openid: Rc<RefCell<protocol::OpenidQueue>>,
}

impl Run {
    fn new(settings: WidgetSettings) -> Self {
        let (driver, handle) = WidgetDriver::new(settings);
        Self {
            handle: Arc::new(handle),
            driver: Some(driver),
            tasks: Vec::new(),
            questions: RefCell::default(),
            identity: RefCell::default(),
            sticker: RefCell::default(),
            alive: Rc::new(Cell::new(true)),
            openid: Rc::default(),
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.alive.set(false);
        for task in &self.tasks {
            task.abort();
        }
        for question in [
            self.questions.take(),
            self.identity.take(),
            self.sticker.take(),
        ]
        .into_iter()
        .flatten()
        {
            question.abort();
        }
    }
}

impl Run {
    fn watch(&self, questions: glib::JoinHandle<()>) {
        self.questions.replace(Some(questions));
    }

    // The previous identity question has ended. `release_held` runs with no await after it, so
    // nothing is left to abort.
    fn watch_identity(&self, question: glib::JoinHandle<()>) {
        self.identity.replace(Some(question));
    }
}

impl Bridge {
    pub(super) fn new(
        room: matrix_sdk::Room,
        id: &str,
        url: &Url,
        init_on_content_load: bool,
        who: Who,
    ) -> Option<Self> {
        let settings =
            WidgetSettings::new(id.to_owned(), init_on_content_load, url.as_str()).ok()?;
        Some(Self {
            room,
            settings,
            widget: url.clone(),
            who: Rc::new(who),
            open: Questions::default(),
            run: None,
            stickers: None,
        })
    }

    pub(super) fn renew(&mut self) {
        self.run = Some(Run::new(self.settings.clone()));
    }

    pub(super) fn stop(&mut self) {
        self.run = None;
    }

    pub(super) fn questions(&self) -> Questions {
        self.open.clone()
    }

    pub(super) fn set_sticker_sink(&mut self, sink: StickerSink) {
        self.stickers = Some(sink);
    }

    /// The driver must not ask for capabilities before the page can hear it.
    pub(super) fn start(&mut self, view: &webkit6::WebView) {
        let Some(run) = self.run.as_mut() else {
            return;
        };
        let Some(driver) = run.driver.take() else {
            return;
        };
        let (asks, questions) = tokio::sync::mpsc::unbounded_channel();
        run.watch(serve_capability_requests(
            view,
            Rc::clone(&self.who),
            self.open.clone(),
            questions,
        ));
        let room = self.room.clone();
        run.tasks
            .push(crate::support::runtime::spawn_abortable(async move {
                if driver.run(room, Consent { asks }).await.is_err() {
                    tracing::debug!("widget driver stopped with error");
                }
            }));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let handle = Arc::clone(&run.handle);
        run.tasks
            .push(crate::support::runtime::spawn_abortable(async move {
                while let Some(message) = handle.recv().await {
                    if tx.send(message).is_err() {
                        break;
                    }
                }
            }));
        let weak = view.downgrade();
        let alive = Rc::clone(&run.alive);
        let widget = self.widget.clone();
        glib::spawn_future_local(async move {
            while let Some(message) = rx.recv().await {
                let Some(view) = weak.upgrade() else {
                    break;
                };
                if !alive.get() {
                    break;
                }
                deliver(&view, &widget, &message);
            }
        });
    }

    /// Drops a message of another origin or unexpected kind. An `OpenID` request reaches the driver
    /// only after the user allows it.
    pub(super) fn on_page_message(&self, view: &webkit6::WebView, message: &str) {
        if !protocol::same_origin(&self.widget, view.uri().as_deref()) {
            tracing::debug!("widget message from another origin dropped");
            return;
        }
        let Some(run) = self.run.as_ref() else {
            tracing::debug!("widget message came with no driver");
            return;
        };
        match protocol::inbound(message) {
            protocol::Inbound::Openid(message) => self.ask_identity(view, run, message),
            protocol::Inbound::Forward(message) => send(&run.handle, message),
            protocol::Inbound::Sticker(message) => self.take_sticker(view, run, &message),
            protocol::Inbound::Drop => tracing::debug!("widget message dropped"),
        }
    }
}

impl Bridge {
    fn ask_identity(&self, view: &webkit6::WebView, run: &Run, message: String) {
        if !run.openid.borrow_mut().hold(message) {
            return;
        }
        let handle = Arc::clone(&run.handle);
        let alive = Rc::clone(&run.alive);
        let queue = Rc::clone(&run.openid);
        let who = Rc::clone(&self.who);
        let open = self.open.clone();
        let widget = self.widget.clone();
        let weak = view.downgrade();
        run.watch_identity(glib::spawn_future_local(async move {
            let Some(view) = weak.upgrade() else {
                return;
            };
            let asking = open.asking();
            let allowed = super::consent::ask_identity(view.as_ref(), &who.name, &who.key).await;
            drop(asking);
            let held = queue.borrow_mut().release_held();
            if !alive.get() {
                return;
            }
            for message in held {
                if allowed {
                    send(&handle, message);
                } else if let Some(reply) = protocol::openid_blocked_reply(&message) {
                    deliver(&view, &widget, &reply);
                }
            }
        }));
    }
}

impl Bridge {
    fn take_sticker(&self, view: &webkit6::WebView, run: &Run, message: &str) {
        let refuse = |text: &str| {
            let error = serde_json::json!({ "error": { "message": text } });
            if let Some(reply) = protocol::reply(message, error) {
                deliver(view, &self.widget, &reply);
            }
        };
        let (Some(sink), Some(picked)) = (self.stickers.clone(), protocol::sticker_of(message))
        else {
            refuse("Breve takes a sticker only from the sticker picker.");
            return;
        };
        let alive = Rc::clone(&run.alive);
        let who = Rc::clone(&self.who);
        let open = self.open.clone();
        let widget = self.widget.clone();
        let message = message.to_owned();
        let weak = view.downgrade();
        let question = glib::spawn_future_local(async move {
            let Some(view) = weak.upgrade() else {
                return;
            };
            let asking = open.asking();
            let allowed =
                super::consent::ask_sticker(view.as_ref(), &who.name, &who.sticker_key).await;
            drop(asking);
            if !alive.get() {
                return;
            }
            let response = if allowed {
                sink(picked);
                serde_json::json!({})
            } else {
                serde_json::json!({ "error": { "message": "The user didn't allow stickers." } })
            };
            if let Some(reply) = protocol::reply(&message, response) {
                deliver(&view, &widget, &reply);
            }
        });
        if let Some(old) = run.sticker.replace(Some(question)) {
            old.abort();
        }
    }
}

fn serve_capability_requests(
    view: &webkit6::WebView,
    who: Rc<Who>,
    open: Questions,
    mut questions: tokio::sync::mpsc::UnboundedReceiver<Ask>,
) -> glib::JoinHandle<()> {
    let weak = view.downgrade();
    glib::spawn_future_local(async move {
        while let Some((asked, reply)) = questions.recv().await {
            let Some(view) = weak.upgrade() else {
                break;
            };
            let asking = open.asking();
            let granted = super::consent::ask_capabilities(
                view.as_ref(),
                &who.name,
                &who.key,
                &asked,
                who.personal,
            )
            .await;
            drop(asking);
            let _ = reply.send(granted);
        }
    })
}

fn send(handle: &WidgetDriverHandle, message: String) {
    if !handle.send(message) {
        tracing::debug!("widget message came after driver stopped");
    }
}

fn deliver(view: &webkit6::WebView, widget: &Url, message: &str) {
    if !protocol::same_origin(widget, view.uri().as_deref()) {
        tracing::debug!("widget message for another origin dropped");
        return;
    }
    view.evaluate_javascript(
        &protocol::deliver_call(message),
        None,
        None,
        gtk::gio::Cancellable::NONE,
        |_| {},
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mark(Rc<Cell<bool>>);

    impl Drop for Mark {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }

    #[test]
    fn question_open_until_guard_drops() {
        let questions = Questions::default();
        assert!(!questions.any_open());
        let one = questions.asking();
        let two = questions.asking();
        assert!(questions.any_open());
        drop(one);
        assert!(questions.any_open());
        drop(two);
        assert!(!questions.any_open());
    }

    #[test]
    fn new_document_aborts_old_questions() {
        skip_without_gtk!();
        let settings = WidgetSettings::new("w".to_owned(), false, "https://widget.example/w")
            .expect("settings");
        let run = Run::new(settings);
        let dropped = Rc::new(Cell::new(false));
        let mark = Mark(Rc::clone(&dropped));
        run.watch(glib::spawn_future_local(async move {
            let _mark = mark;
            std::future::pending::<()>().await;
        }));
        crate::test_support::pump();
        assert!(!dropped.get());
        drop(run);
        assert!(crate::test_support::pump_until(|| dropped.get()));
    }
}
