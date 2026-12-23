use crate::support::generation::SharedGeneration;
use std::collections::BTreeSet;
use std::sync::Mutex;

use futures_util::StreamExt;
use matrix_sdk::ruma::events::media_preview_config::InviteAvatars;
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk::{Client, Room};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::domain::media_preview::{room_is_private, should_preview, Config, MediaPolicy};

static CURRENT: Mutex<Option<Config>> = Mutex::new(None);
static WATCH: Mutex<Option<tokio::task::AbortHandle>> = Mutex::new(None);
static REVEALED: Mutex<BTreeSet<(OwnedRoomId, String)>> = Mutex::new(BTreeSet::new());
static EPOCH: SharedGeneration = SharedGeneration::new();

pub(crate) fn current() -> Option<Config> {
    *crate::support::locks::lock(&CURRENT)
}

fn store(config: Config) -> bool {
    let mut held = crate::support::locks::lock(&CURRENT);
    let changed = *held != Some(config);
    *held = Some(config);
    changed
}

#[cfg(test)]
pub(crate) fn hold(config: Config) {
    store(config);
}

/// `None` while the settings are unknown, so the fetch waits and re-runs when the copy changes. Own
/// media always shows.
pub(crate) fn media_allowed(room: &Room, sender_is_self: bool) -> Option<bool> {
    verdict(
        with_limits(current()),
        room_is_private(room.join_rule().as_ref()),
        sender_is_self,
    )
}

fn verdict(config: Option<Config>, private: bool, sender_is_self: bool) -> Option<bool> {
    match config {
        Some(config) => Some(should_preview(config.media, private, sender_is_self)),
        None => sender_is_self.then_some(true),
    }
}

pub(crate) fn invite_avatars_allowed() -> Option<bool> {
    with_limits(current()).map(|config| config.invite_avatars)
}

pub(crate) fn with_limits_now() -> Option<Config> {
    with_limits(current())
}

fn with_limits(config: Option<Config>) -> Option<Config> {
    use crate::domain::parental::Limit;
    use crate::support::parent_lock::blocks;
    let mut config = config?;
    if blocks(Limit::PrivateMedia) && config.media == MediaPolicy::Always {
        config.media = MediaPolicy::Private;
    }
    if blocks(Limit::InvitePictures) {
        config.invite_avatars = false;
    }
    Some(config)
}

pub(crate) fn parent_hides(room: &Room) -> bool {
    crate::support::parent_lock::blocks(crate::domain::parental::Limit::PrivateMedia)
        && !room_is_private(room.join_rule().as_ref())
}

/// Own files, revealed files, audio and documents stay open.
pub(crate) fn parent_hides_file(room: &Room, file: &super::RoomFile) -> bool {
    use matrix_sdk::media::UniqueKey;
    (file.kind.is_image_or_gif() || file.kind == super::FileKind::Video)
        && file.sender_id != room.own_user_id().as_str()
        && parent_hides(room)
        && !revealed(room.room_id(), &file.source.unique_key())
}

pub(crate) fn forget_revealed() {
    crate::support::locks::lock(&REVEALED).clear();
}

/// `changed` runs on the GTK thread.
pub(crate) fn set_client(client: Client, changed: fn()) {
    clear_client();
    let epoch = EPOCH.current();
    let (tx, mut updates) = unbounded_channel();
    let task = crate::support::runtime::spawn_abortable(follow(client, tx));
    *crate::support::locks::lock(&WATCH) = Some(task);
    glib::spawn_future_local(async move {
        while let Some(config) = updates.recv().await {
            if EPOCH.is_current(epoch) && store(config) {
                changed();
            }
        }
    });
}

pub(crate) fn clear_client() {
    EPOCH.bump();
    if let Some(task) = crate::support::locks::lock(&WATCH).take() {
        task.abort();
    }
    *crate::support::locks::lock(&CURRENT) = None;
    crate::support::locks::lock(&REVEALED).clear();
}

pub(crate) fn reveal(room: &RoomId, key: &str) {
    crate::support::locks::lock(&REVEALED).insert((room.to_owned(), key.to_owned()));
}

pub(crate) fn revealed(room: &RoomId, key: &str) -> bool {
    crate::support::locks::lock(&REVEALED).contains(&(room.to_owned(), key.to_owned()))
}

async fn follow(client: Client, tx: UnboundedSender<Config>) {
    match client.account().observe_media_preview_config().await {
        Ok((initial, updates)) => {
            let first = initial
                .as_ref()
                .map(Config::from_content)
                .unwrap_or_default();
            if tx.send(first).is_err() {
                return;
            }
            futures_util::pin_mut!(updates);
            while let Some(content) = updates.next().await {
                if tx.send(Config::from_content(&content)).is_err() {
                    return;
                }
            }
        }
        Err(error) => {
            tracing::warn!(%error, "failed to read media preview settings");
            tx.send(Config::default()).ok();
        }
    }
}

/// The SDK reads the stable and unstable types and writes the unstable one. Reads the event first
/// so the other choice stays.
pub(crate) async fn set_media_policy(
    client: &Client,
    policy: MediaPolicy,
) -> Result<(), crate::domain::error_text::Failure> {
    let epoch = EPOCH.current();
    client
        .account()
        .set_media_previews_display_policy(policy.to_previews())
        .await?;
    update(client, epoch, |config| config.media = policy).await;
    Ok(())
}

pub(crate) async fn set_invite_avatars(
    client: &Client,
    show: bool,
) -> Result<(), crate::domain::error_text::Failure> {
    let value = if show {
        InviteAvatars::On
    } else {
        InviteAvatars::Off
    };
    let epoch = EPOCH.current();
    client
        .account()
        .set_invite_avatars_display_policy(value)
        .await?;
    update(client, epoch, |config| config.invite_avatars = show).await;
    Ok(())
}

// With no copy yet the other choice is unknown, so read the event first. `epoch` is the session
// that sent the write, and a later session keeps its own copy.
async fn update(client: &Client, epoch: u64, edit: impl FnOnce(&mut Config)) {
    let current_session = || EPOCH.is_current(epoch);
    if !current_session() {
        return;
    }
    let mut config = match current() {
        Some(config) => config,
        None => client
            .account()
            .fetch_media_preview_config_event_content()
            .await
            .ok()
            .flatten()
            .map(|content| Config::from_content(&content))
            .unwrap_or_default(),
    };
    edit(&mut config);
    // `clear_client` bumps the epoch before emptying, so check under the lock.
    let mut held = crate::support::locks::lock(&CURRENT);
    if current_session() {
        *held = Some(config);
    }
}

#[cfg(test)]
mod tests {

    use matrix_sdk_test::async_test;
    use serde_json::json;
    use wiremock::matchers::{body_json, method, path_regex};
    use wiremock::{Mock, ResponseTemplate};

    use super::*;

    const UNSTABLE: &str = r"/account_data/io\.element\.msc4278\.media_preview_config$";
    const STABLE: &str = r"/account_data/m\.media_preview_config$";

    fn not_found() -> ResponseTemplate {
        ResponseTemplate::new(404).set_body_json(json!({"errcode": "M_NOT_FOUND", "error": "no"}))
    }

    fn config(media: MediaPolicy, invite_avatars: bool) -> Config {
        Config {
            media,
            invite_avatars,
        }
    }

    #[test]
    fn nothing_known_before_first_read() {
        assert_eq!(current(), None);
        assert_eq!(invite_avatars_allowed(), None);
    }

    #[test]
    fn unchanged_copy_is_no_change() {
        assert!(store(Config::default()));
        assert!(!store(Config::default()));
        assert!(store(config(MediaPolicy::Never, true)));
        assert_eq!(current(), Some(config(MediaPolicy::Never, true)));
    }

    #[test]
    fn parental_limits_tighten_copy() {
        let open = config(MediaPolicy::Always, true);
        crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        assert_eq!(
            with_limits(Some(open)),
            Some(config(MediaPolicy::Private, false))
        );
        assert_eq!(
            with_limits(Some(config(MediaPolicy::Never, true))),
            Some(config(MediaPolicy::Never, false)),
            "a stricter choice stays"
        );
        assert_eq!(with_limits(None), None);
        crate::support::parent_lock::hold(None);
        assert_eq!(with_limits(Some(open)), Some(open));
    }

    #[async_test]
    async fn test_parent_hides_public_room_media() {
        use matrix_sdk::ruma::events::room::join_rules::JoinRule;
        use matrix_sdk::ruma::room_id;
        use matrix_sdk_test::{event_factory::EventFactory, JoinedRoomBuilder};

        use crate::matrix::FileKind;
        let (server, client) = crate::test_support::mock_client().await;
        let me = client.user_id().expect("signed in").to_owned();
        let f = EventFactory::new().sender(&me);
        let (open, closed) = (room_id!("!open:localhost"), room_id!("!closed:localhost"));
        server
            .mock_sync()
            .ok_and_run(&client, |builder| {
                for (id, rule) in [(open, JoinRule::Public), (closed, JoinRule::Invite)] {
                    builder.add_joined_room(
                        JoinedRoomBuilder::new(id).add_state_event(f.room_join_rules(rule)),
                    );
                }
            })
            .await;
        let (open, closed) = (client.get_room(open), client.get_room(closed));
        let (open, closed) = (open.expect("a room"), closed.expect("a room"));
        let file = |kind, sender: &str| crate::matrix::RoomFile {
            event_id: Some("$a".to_owned()),
            sender: String::new(),
            sender_id: sender.to_owned(),
            timestamp_ms: 1,
            ..crate::test_support::room_file(kind)
        };
        let theirs = file(FileKind::Image, "@bob:localhost");
        crate::support::parent_lock::hold(None);
        assert!(!parent_hides_file(&open, &theirs), "no controls");
        crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        assert!(parent_hides_file(&open, &theirs));
        assert!(!parent_hides_file(&closed, &theirs), "a private room");
        assert!(!parent_hides_file(
            &open,
            &file(FileKind::Image, me.as_str())
        ));
        assert!(!parent_hides_file(
            &open,
            &file(FileKind::Document, "@bob:localhost")
        ));
        reveal(open.room_id(), "mxc://hs/a");
        assert!(!parent_hides_file(&open, &theirs), "a parent showed it");
        forget_revealed();
        assert!(parent_hides_file(&open, &theirs), "changed limits hide it");
        crate::support::parent_lock::hold(None);
    }

    #[test]
    fn sign_out_empties_copy() {
        store(config(MediaPolicy::Never, false));
        clear_client();
        assert_eq!(current(), None);
    }

    #[test]
    fn reveal_applies_per_room_file() {
        let room = matrix_sdk::ruma::room_id!("!shown:localhost");
        let other = matrix_sdk::ruma::room_id!("!other:localhost");
        assert!(!revealed(room, "mxc://hs/a"));
        reveal(room, "mxc://hs/a");
        assert!(revealed(room, "mxc://hs/a"));
        assert!(!revealed(room, "mxc://hs/b"), "another file asks again");
        assert!(!revealed(other, "mxc://hs/a"), "another room asks again");
        clear_client();
        assert!(!revealed(room, "mxc://hs/a"), "new session asks again");
    }

    #[test]
    fn media_waits_unless_own() {
        assert_eq!(verdict(None, false, false), None);
        assert_eq!(verdict(None, true, true), Some(true));
    }

    #[test]
    fn settings_decide_others_media() {
        let private = Some(config(MediaPolicy::Private, true));
        assert_eq!(verdict(private, true, false), Some(true));
        assert_eq!(verdict(private, false, false), Some(false));
        let never = Some(config(MediaPolicy::Never, true));
        assert_eq!(verdict(never, true, false), Some(false));
        assert_eq!(verdict(never, true, true), Some(true));
        assert_eq!(verdict(Some(Config::default()), false, false), Some(true));
    }

    #[test]
    fn pictures_switch_follows_copy() {
        store(config(MediaPolicy::Always, false));
        assert_eq!(invite_avatars_allowed(), Some(false));
        store(config(MediaPolicy::Always, true));
        assert_eq!(invite_avatars_allowed(), Some(true));
    }

    // The write uses the unstable type, which Element reads.
    #[async_test]
    async fn test_policy_write_preserves_other_choice() {
        let (server, client) = crate::test_support::mock_client().await;
        Mock::given(method("GET"))
            .and(path_regex(STABLE))
            .respond_with(not_found())
            .mount(server.server())
            .await;
        Mock::given(method("GET"))
            .and(path_regex(UNSTABLE))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"invite_avatars": "off"})),
            )
            .mount(server.server())
            .await;
        Mock::given(method("PUT"))
            .and(path_regex(UNSTABLE))
            .and(body_json(
                json!({"media_previews": "private", "invite_avatars": "off"}),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .expect(1)
            .mount(server.server())
            .await;

        set_media_policy(&client, MediaPolicy::Private)
            .await
            .expect("the write");
        assert_eq!(current(), Some(config(MediaPolicy::Private, false)));
    }

    #[async_test]
    async fn test_refused_write_changes_no_copy() {
        let (server, client) = crate::test_support::mock_client().await;
        for kind in [STABLE, UNSTABLE] {
            Mock::given(method("GET"))
                .and(path_regex(kind))
                .respond_with(not_found())
                .mount(server.server())
                .await;
        }
        Mock::given(method("PUT"))
            .and(path_regex(UNSTABLE))
            .respond_with(
                ResponseTemplate::new(403)
                    .set_body_json(json!({"errcode": "M_FORBIDDEN", "error": "no"})),
            )
            .mount(server.server())
            .await;

        assert!(set_invite_avatars(&client, false).await.is_err());
        assert_eq!(current(), None);
    }

    // A sign-out and the next sign-in happen while the write of the old account is in flight.
    #[async_test]
    async fn test_ended_write_spares_next() {
        let (server, client) = crate::test_support::mock_client().await;
        for kind in [STABLE, UNSTABLE] {
            Mock::given(method("GET"))
                .and(path_regex(kind))
                .respond_with(not_found())
                .mount(server.server())
                .await;
        }
        Mock::given(method("PUT"))
            .and(path_regex(UNSTABLE))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({}))
                    .set_delay(std::time::Duration::from_millis(300)),
            )
            .mount(server.server())
            .await;
        let next = config(MediaPolicy::Never, true);
        let switch = async {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            clear_client();
            hold(next);
        };
        let (written, ()) = tokio::join!(set_media_policy(&client, MediaPolicy::Always), switch);
        assert!(written.is_ok());
        assert_eq!(current(), Some(next));

        clear_client();
        let (written, ()) = tokio::join!(set_invite_avatars(&client, false), async {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            clear_client();
        });
        assert!(written.is_ok());
        assert_eq!(current(), None, "no copy before read");
    }
}
