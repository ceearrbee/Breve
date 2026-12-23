use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::domain::parental::{Limit, Moment, Settings};

mod anchor;
mod record;

pub(crate) use anchor::{install_command, remove_command, NotDone};
use record::{Key, Parent, Record};

const KEYRING_TYPE: &str = "parental-controls";
const KEYRING_LABEL: &str = "Breve parental controls";
const ROUNDS: u32 = 200_000;
pub(crate) const UNLOCKED_FOR: Duration = Duration::from_mins(10);
const TRIES: u32 = 5;
const WAIT: Duration = Duration::from_secs(30);
const READ_AGAIN: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tries {
    wrong: u32,
    wait_until: Option<Instant>,
}

impl Tries {
    pub(crate) fn wait(self, now: Instant) -> Option<Duration> {
        self.wait_until
            .and_then(|until| until.checked_duration_since(now))
            .filter(|left| !left.is_zero())
    }

    pub(crate) fn note(&mut self, right: bool, now: Instant) {
        if right {
            *self = Self::default();
            return;
        }
        self.wrong += 1;
        if self.wrong >= TRIES {
            self.wrong = 0;
            self.wait_until = Some(now + WAIT);
        }
    }
}

struct State {
    anchor: Option<Parent>,
    record: Option<Record>,
    // A keyring read worked, so an absent `record` means no parent password.
    read: bool,
    key: Option<Key>,
    unlocked_until: Option<Instant>,
    tries: Tries,
    // Counts local changes of `record`, so a keyring read that raced one is dropped.
    edits: u64,
    // Writes not yet stored. A read that ends during one is dropped, and a write's end bumps
    // `edits` for a read that started during it.
    writing: u32,
}

static STATE: Mutex<State> = Mutex::new(State {
    anchor: None,
    record: None,
    read: false,
    key: None,
    unlocked_until: None,
    tries: Tries {
        wrong: 0,
        wait_until: None,
    },
    edits: 0,
    writing: 0,
});

thread_local! {
    static CHANGED: RefCell<Vec<fn()>> = const { RefCell::new(Vec::new()) };
}

fn state() -> std::sync::MutexGuard<'static, State> {
    crate::support::locks::lock(&STATE)
}

impl State {
    fn settings(&self) -> Option<Settings> {
        record::effective(self.anchor.as_ref(), self.record.as_ref())
    }

    fn editable(&self, now: Instant) -> bool {
        let set = self.anchor.is_some() || self.record.is_some();
        !set || (self.key.is_some() && self.unlocked_until.is_some_and(|until| now < until))
    }
}

pub(crate) fn current() -> Option<Settings> {
    state().settings()
}

pub(crate) fn blocks(limit: Limit) -> bool {
    current().is_some_and(|settings| settings.blocks(limit))
}

pub(crate) fn resting_until() -> Option<u8> {
    current()?.resting_until(moment(&system_time()?)?)
}

pub(crate) fn closing_soon() -> Option<glib::DateTime> {
    closing_after(&current()?, &system_time()?)
}

fn closing_after(settings: &Settings, now: &glib::DateTime) -> Option<glib::DateTime> {
    let rests = |at: &glib::DateTime| {
        moment(at).is_some_and(|moment| settings.resting_until(moment).is_some())
    };
    if rests(now) {
        return None;
    }
    (1..=5)
        .filter_map(|minutes| now.add_minutes(minutes).ok())
        .find(rests)
}

// Use the zone of /etc/localtime, so a `TZ` set at launch doesn't move the allowed hours.
fn system_time() -> Option<glib::DateTime> {
    let zone = glib::TimeZone::from_identifier(Some("/etc/localtime"))
        .unwrap_or_else(glib::TimeZone::local);
    glib::DateTime::now(&zone).ok()
}

fn moment(now: &glib::DateTime) -> Option<Moment> {
    Some(Moment {
        weekday: u8::try_from(now.day_of_week()).ok()?,
        hour: u8::try_from(now.hour()).ok()?,
        unix: now.to_unix(),
    })
}

pub(crate) fn is_set() -> bool {
    let held = state();
    held.anchor.is_some() || held.record.is_some()
}

// Until the limits are read, no limits doesn't mean a parent lifted them.
pub(crate) fn is_known() -> bool {
    let held = state();
    held.read || held.anchor.is_some() || held.record.is_some()
}

pub(crate) fn is_on() -> bool {
    current().is_some_and(|settings| settings.enabled)
}

pub(crate) fn is_protected() -> bool {
    state().anchor.is_some()
}

pub(crate) fn is_unlocked() -> bool {
    state()
        .unlocked_until
        .is_some_and(|until| Instant::now() < until)
}

pub(crate) fn lock() {
    let mut held = state();
    held.unlocked_until = None;
    held.key = None;
}

pub(crate) fn connect_changed(f: fn()) {
    CHANGED.with_borrow_mut(|list| list.push(f));
}

fn notify() {
    let list = CHANGED.with_borrow(Clone::clone);
    for f in list {
        f();
    }
}

#[cfg(test)]
pub(crate) fn hold(settings: Option<Settings>) {
    let mut held = state();
    held.anchor = None;
    held.record = settings.map(|settings| Key::new("test", 1).sign(&settings));
    held.read = true;
}

#[cfg(test)]
pub(crate) fn hold_unread() {
    hold(None);
    state().read = false;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    Wrong,
    Wait(Duration),
    NotSaved,
}

pub(crate) async fn check(password: String) -> Result<Option<Key>, Refusal> {
    let (owner, wait) = {
        let held = state();
        let owner = record::owner(held.anchor.as_ref(), held.record.as_ref()).cloned();
        (owner, held.tries.wait(Instant::now()))
    };
    if let Some(left) = wait {
        return Err(Refusal::Wait(left));
    }
    let Some(owner) = owner else {
        return Ok(None);
    };
    let key = crate::support::runtime::spawn_blocking_tokio(move || owner.unlock(&password))
        .await
        .ok()
        .flatten();
    let now = Instant::now();
    let mut held = state();
    held.tries.note(key.is_some(), now);
    match key {
        Some(key) => Ok(Some(key)),
        None => Err(held.tries.wait(now).map_or(Refusal::Wrong, Refusal::Wait)),
    }
}

pub(crate) async fn unlock(password: String) -> Result<(), Refusal> {
    if let Some(key) = check(password).await? {
        let mut held = state();
        held.key = Some(key);
        held.unlocked_until = Some(Instant::now() + UNLOCKED_FOR);
    }
    Ok(())
}

/// Call before a session opens, and again to pick up another profile's edits.
pub(crate) async fn load() {
    let started = state().edits;
    let known = is_known();
    let read = crate::support::runtime::spawn_tokio(async move {
        let first = read().await;
        if known || first.is_ok() {
            return first;
        }
        tokio::time::sleep(READ_AGAIN).await;
        read().await
    })
    .await
    .unwrap_or_else(|_| Err("the read stopped".to_owned()));
    match &read {
        Err(error) if known => {
            tracing::warn!(%error, "the keyring didn't answer; the parental controls copy is kept");
        }
        Err(error) => tracing::warn!(%error, "the parental controls can't be read yet"),
        Ok(_) => {}
    }
    let anchor = crate::support::runtime::spawn_blocking_tokio(anchor::read)
        .await
        .unwrap_or_else(|_| Some(Parent::default()));
    let changed = {
        let mut held = state();
        let raced = held.edits != started || held.writing > 0;
        // The first read that works counts as a change: a clear can wait on it.
        let before = (held.settings(), held.anchor.clone(), held.read);
        held.read |= read.is_ok();
        held.record = after_read(held.record.clone(), read, raced);
        held.anchor = anchor;
        let owner = record::owner(held.anchor.as_ref(), held.record.as_ref());
        if held.key.as_ref().map(Key::parent) != owner {
            held.key = None;
            held.unlocked_until = None;
        }
        before != (held.settings(), held.anchor.clone(), held.read)
    };
    if changed {
        notify();
    }
}

// A failed or raced read keeps the held copy. Before the first read that means off, unless the
// anchor says otherwise.
fn after_read(
    held: Option<Record>,
    read: Result<Option<Record>, String>,
    raced: bool,
) -> Option<Record> {
    if raced {
        return held;
    }
    read.unwrap_or(held)
}

fn may_edit() -> bool {
    state().editable(Instant::now())
}

pub(crate) async fn set_password(password: String) -> Result<(), String> {
    if !may_edit() {
        return Err("locked".to_owned());
    }
    // Another profile process can have edited the item or set a password since this one loaded.
    if is_set() {
        load().await;
        if !is_set() || !may_edit() {
            return Err("locked".to_owned());
        }
    } else {
        // A failed read can't rule that out, and the write below would replace it.
        if let Some(stored) = crate::support::runtime::spawn_tokio(read())
            .await
            .map_err(|error| error.to_string())??
        {
            {
                let mut held = state();
                held.record = Some(stored);
                held.edits += 1;
            }
            notify();
            return Err("a parent password is already set".to_owned());
        }
    }
    if is_protected() {
        return Err("an administrator's anchor holds the password".to_owned());
    }
    let settings = current().unwrap_or_default();
    let (key, record) = crate::support::runtime::spawn_blocking_tokio(move || {
        let key = Key::new(&password, ROUNDS);
        let record = key.sign(&settings);
        (key, record)
    })
    .await
    .map_err(|error| error.to_string())?;
    write(record).await?;
    let mut held = state();
    held.key = Some(key);
    held.unlocked_until = Some(Instant::now() + UNLOCKED_FOR);
    Ok(())
}

pub(crate) async fn update(edit: impl FnOnce(&mut Settings)) -> Result<(), String> {
    // Another profile process can have edited the item since this one read it.
    load().await;
    let record = {
        let held = state();
        let (true, Some(key), Some(mut settings)) = (
            held.editable(Instant::now()),
            held.key.as_ref(),
            held.settings(),
        ) else {
            return Err("locked".to_owned());
        };
        edit(&mut settings);
        key.sign(&settings)
    };
    write(record).await
}

pub(crate) async fn remove() -> Result<(), String> {
    if !may_edit() {
        return Err("locked".to_owned());
    }
    if is_protected() {
        return Err("an administrator's anchor holds the password".to_owned());
    }
    crate::support::runtime::spawn_tokio_to_end(async {
        let keyring = crate::profile::keyring::open().await?;
        crate::profile::keyring::delete_for(&keyring, attributes(), None).await
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())?;
    {
        let mut held = state();
        held.record = None;
        held.key = None;
        held.unlocked_until = None;
        held.edits += 1;
    }
    notify();
    Ok(())
}

pub(crate) async fn add_hour(password: String) -> Result<(), Refusal> {
    let Some(key) = check(password).await? else {
        return Ok(());
    };
    // Another profile process can have edited the item since this one read it.
    load().await;
    let record = {
        let held = state();
        let owner = record::owner(held.anchor.as_ref(), held.record.as_ref());
        let (true, Some(mut settings), Some(now)) =
            (owner == Some(key.parent()), held.settings(), system_time())
        else {
            return Err(Refusal::NotSaved);
        };
        settings.extra_until = Some(now.to_unix() + 3600);
        key.sign(&settings)
    };
    write(record).await.map_err(|error| {
        tracing::warn!(%error, "saving the extra hour failed");
        Refusal::NotSaved
    })
}

pub(crate) fn protect_command() -> Option<String> {
    let held = state();
    if held.anchor.is_some() || !held.editable(Instant::now()) {
        return None;
    }
    held.key.as_ref().map(|key| install_command(key.parent()))
}

pub(crate) async fn protect() -> Result<(), NotDone> {
    let parent = {
        let held = state();
        match (&held.anchor, held.editable(Instant::now()), &held.key) {
            (None, true, Some(key)) => key.parent().clone(),
            _ => return Err("locked".to_owned().into()),
        }
    };
    anchor::install(&parent).await?;
    load().await;
    Ok(())
}

pub(crate) async fn unprotect() -> Result<(), NotDone> {
    if !may_edit() {
        return Err("locked".to_owned().into());
    }
    anchor::remove().await?;
    load().await;
    Ok(())
}

fn attributes() -> HashMap<&'static str, &'static str> {
    HashMap::from([
        ("application", crate::config::APP_ID),
        ("type", KEYRING_TYPE),
    ])
}

async fn read() -> Result<Option<Record>, String> {
    let keyring = crate::profile::keyring::open()
        .await
        .map_err(|error| error.to_string())?;
    let items = crate::profile::keyring::search_for(&keyring, attributes(), None)
        .await
        .map_err(|error| error.to_string())?;
    let Some(item) = items.first() else {
        return Ok(None);
    };
    let secret = item.secret().await.map_err(|error| error.to_string())?;
    Ok(Some(Record::parse(&secret)))
}

// The copy changes first, so a second edit during the write builds on this one.
async fn write(record: Record) -> Result<(), String> {
    let json = serde_json::to_vec(&record).map_err(|error| error.to_string())?;
    let previous = {
        let mut held = state();
        held.edits += 1;
        held.writing += 1;
        held.record.replace(record.clone())
    };
    let stored = crate::support::runtime::spawn_tokio_to_end(async move {
        let keyring = crate::profile::keyring::open().await?;
        crate::profile::keyring::store_for(&keyring, KEYRING_LABEL, attributes(), json, None).await
    })
    .await
    .map_err(|error| error.to_string())
    .and_then(|stored| stored.map_err(|error| error.to_string()));
    {
        let mut held = state();
        held.writing -= 1;
        held.edits += 1;
    }
    if stored.is_err() {
        {
            let mut held = state();
            let now = held.record.take();
            held.record = rolled_back(now, &record, previous);
            held.edits += 1;
        }
    }
    // Not before the write ends: a listener declines invites, which a rollback can't undo.
    notify();
    stored
}

fn rolled_back(now: Option<Record>, written: &Record, previous: Option<Record>) -> Option<Record> {
    if now.as_ref() == Some(written) {
        previous
    } else {
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(password: &str) -> Record {
        Key::new(password, 10).sign(&Settings::default())
    }

    fn held(anchor: Option<Parent>, record: Option<Record>, key: Option<Key>) -> State {
        State {
            anchor,
            record,
            read: true,
            unlocked_until: key.as_ref().map(|_| Instant::now() + UNLOCKED_FOR),
            key,
            tries: Tries::default(),
            edits: 0,
            writing: 0,
        }
    }

    #[test]
    fn closing_named_five_minutes_before() {
        let settings = Settings::default();
        let monday = |hour, minute| {
            glib::DateTime::from_utc(2026, 12, 21, hour, minute, 30.0).expect("a time")
        };
        let named = |settings: &Settings, now: &glib::DateTime| {
            closing_after(settings, now)
                .and_then(|at| at.format("%H:%M").ok())
                .map(|text| text.to_string())
        };
        assert_eq!(named(&settings, &monday(19, 54)), None);
        assert_eq!(named(&settings, &monday(19, 55)).as_deref(), Some("20:00"));
        assert_eq!(named(&settings, &monday(19, 59)).as_deref(), Some("20:00"));
        assert_eq!(named(&settings, &monday(20, 0)), None, "already closed");
        let extra = Settings {
            extra_until: Some(monday(20, 37).to_unix()),
            ..Settings::default()
        };
        assert_eq!(named(&extra, &monday(19, 57)), None, "the hour runs on");
        assert_eq!(named(&extra, &monday(20, 33)).as_deref(), Some("20:37"));
        let free = Settings {
            hours: None,
            ..Settings::default()
        };
        assert_eq!(named(&free, &monday(19, 57)), None);
    }

    #[test]
    fn five_wrong_tries_wait() {
        let now = Instant::now();
        let mut tries = Tries::default();
        for _ in 0..4 {
            tries.note(false, now);
            assert_eq!(tries.wait(now), None);
        }
        tries.note(false, now);
        assert_eq!(tries.wait(now), Some(WAIT));
        assert_eq!(tries.wait(now + WAIT), None, "the wait ends");
    }

    #[test]
    fn right_try_resets_count() {
        let now = Instant::now();
        let mut tries = Tries::default();
        for _ in 0..4 {
            tries.note(false, now);
        }
        tries.note(true, now);
        tries.note(false, now);
        assert_eq!(tries.wait(now), None);
    }

    #[test]
    fn keyring_error_keeps_held_record() {
        let held = Some(record("pw"));
        assert_eq!(
            after_read(held.clone(), Err("no keyring".into()), false),
            held
        );
        assert_eq!(
            after_read(held, Ok(None), false),
            None,
            "a deleted item turns it off"
        );
        assert_eq!(after_read(None, Err("no keyring".into()), false), None);
    }

    #[test]
    fn unread_limits_are_not_known() {
        hold_unread();
        assert!(!is_known());
        hold(None);
        assert!(is_known(), "no password");
    }

    #[test]
    fn raced_read_keeps_local_edit() {
        let held = Some(record("pw"));
        assert_eq!(after_read(held.clone(), Ok(None), true), held);
        assert_eq!(after_read(None, Ok(held.clone()), true), None);
    }

    #[test]
    fn locked_record_refuses_edits() {
        let now = Instant::now();
        assert!(held(None, None, None).editable(now), "no password yet");
        assert!(!held(None, Some(record("pw")), None).editable(now));
        let key = Key::new("pw", 10);
        let mut unlocked = held(None, Some(key.sign(&Settings::default())), Some(key));
        assert!(unlocked.editable(now));
        unlocked.unlocked_until = Some(now);
        assert!(!unlocked.editable(now), "the unlock ran out");
    }

    #[test]
    fn anchor_alone_refuses_edits() {
        let key = Key::new("pw", 10);
        let state = held(Some(key.parent().clone()), None, None);
        assert!(!state.editable(Instant::now()));
        assert_eq!(state.settings(), Some(Settings::default()));
    }

    #[test]
    fn failed_write_rolls_back() {
        let old = record("old");
        let new = record("new");
        let later = record("later");
        assert_eq!(
            rolled_back(Some(new.clone()), &new, Some(old.clone())),
            Some(old)
        );
        assert_eq!(
            rolled_back(Some(later.clone()), &new, None),
            Some(later),
            "a newer edit stays"
        );
    }

    #[test]
    fn absent_item_means_off() {
        hold(None);
        assert_eq!(current(), None);
        assert!(!blocks(Limit::Links));
        hold(Some(Settings::default()));
        assert!(blocks(Limit::Links));
        hold(None);
    }

    #[test]
    fn check_leaves_tab_locked() {
        lock();
        hold(Some(Settings::default()));
        let context = glib::MainContext::default();
        assert_eq!(
            context.block_on(check("wrong".to_owned())).err(),
            Some(Refusal::Wrong)
        );
        assert!(context.block_on(check("test".to_owned())).is_ok());
        assert!(!is_unlocked(), "one action only");
        assert_eq!(context.block_on(unlock("test".to_owned())), Ok(()));
        assert!(is_unlocked());
        lock();
        hold(None);
    }
}
