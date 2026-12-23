use adw::subclass::prelude::*;
use gtk::prelude::*;
use matrix_sdk::Client;

use super::{emit, MatrixClientApplication, Signal};
use crate::domain::parental::{Limit, Settings};
use crate::settings::{parental_rules_users, set_parental_rules_user};
use crate::support::parent_lock;

// One write at a time, and each reads the settings after it gets the lock. The newest stays last.
static WRITING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rules {
    Block,
    Clear,
    /// Breve wrote no rules to this account, so any there came from another client.
    Leave,
}

fn rules_for(settings: Option<&Settings>, written: &[String], user: &str) -> Rules {
    if settings.is_some_and(|settings| settings.blocks(Limit::Invites)) {
        Rules::Block
    } else if written.iter().any(|id| id == user) {
        Rules::Clear
    } else {
        Rules::Leave
    }
}

pub(super) fn follow_limits() {
    parent_lock::connect_changed(|| {
        crate::matrix::media_preview::forget_revealed();
        emit(Signal::MediaPreview);
        let client = gtk::gio::Application::default()
            .and_downcast::<MatrixClientApplication>()
            .and_then(|app| app.imp().session.borrow().clone());
        if let Some(client) = client {
            glib::spawn_future_local(write_rules(client, true));
        }
    });
}

/// `presence` also publishes presence. A session start does that itself, before the first sync.
pub(super) async fn write_rules(client: Client, presence: bool) {
    let session = crate::matrix::current_session_generation();
    let _one = WRITING.lock().await;
    let Some(user) = client.user_id().map(ToString::to_string) else {
        return;
    };
    if !crate::matrix::session_is(session) {
        return;
    }
    let settings = parent_lock::current();
    let rules = if parent_lock::is_known() {
        rules_for(settings.as_ref(), &parental_rules_users(), &user)
    } else {
        Rules::Leave
    };
    if rules == Rules::Block {
        // Record before the write, as it takes two requests and one can land without the other.
        set_parental_rules_user(&user, true);
    }
    let shown = presence.then(|| crate::settings::PRESENCE.get());
    let written = crate::support::runtime::spawn_tokio(async move {
        let written = match rules {
            Rules::Leave => Ok(()),
            _ => crate::matrix::invite_permission::apply(&client, settings.as_ref()).await,
        };
        if let Some(shown) = shown {
            crate::matrix::publish_presence(&client, &shown).await;
        }
        if let Some(settings) = &settings {
            crate::matrix::invite_permission::screen_held(&client, settings);
        }
        written
    })
    .await;
    match written {
        Ok(Ok(())) if rules == Rules::Clear => set_parental_rules_user(&user, false),
        Ok(Err(error)) => tracing::warn!(%error, "writing the parental invite rules failed"),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use wiremock::matchers::{method, path_regex};
    use wiremock::{Mock, ResponseTemplate};

    use super::*;

    const ALICE: &str = "@alice:example.org";

    #[test]
    fn only_own_rules_are_cleared() {
        let strict = Settings::default();
        let mut open = Settings::default();
        open.off.insert(Limit::Invites);
        let both = ["@bob:example.org".to_owned(), ALICE.to_owned()];
        assert_eq!(rules_for(Some(&strict), &[], ALICE), Rules::Block);
        assert_eq!(
            rules_for(None, &both, ALICE),
            Rules::Clear,
            "removed offline"
        );
        assert_eq!(rules_for(Some(&open), &both, ALICE), Rules::Clear);
        assert_eq!(rules_for(None, &[], ALICE), Rules::Leave);
        assert_eq!(rules_for(None, &both[..1], ALICE), Rules::Leave);
    }

    // A homeserver that answers each GET with `held` and takes each PUT.
    async fn homeserver(held: serde_json::Value) -> (MatrixMockServer, Client) {
        let (server, client) = crate::test_support::mock_client().await;
        for (verb, body) in [("GET", held), ("PUT", serde_json::json!({}))] {
            Mock::given(method(verb))
                .and(path_regex(r"/account_data/"))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .mount(server.server())
                .await;
        }
        (server, client)
    }

    async fn puts(server: &MatrixMockServer) -> Vec<serde_json::Value> {
        let sent = server.server().received_requests().await;
        sent.unwrap_or_default()
            .iter()
            .filter(|request| request.method.as_str() == "PUT")
            .map(|request| request.body_json().expect("JSON"))
            .collect()
    }

    #[test]
    fn earlier_rules_kept_then_restored() {
        if !crate::test_support::use_build_schema() {
            return;
        }
        let _dirs = crate::test_support::isolate_user_dirs();
        crate::matrix::set_session_active(true);
        let context = glib::MainContext::new();
        let theirs = serde_json::json!({ "blocked_users": ["@bob:example.org"] });
        let answer = theirs.clone();
        let (server, client) =
            context.block_on(crate::test_support::on_runtime(homeserver(answer)));
        let user = client.user_id().expect("signed in").to_string();
        parent_lock::hold(Some(Settings::default()));
        context.block_on(write_rules(client, false));
        assert_eq!(parental_rules_users(), [user]);
        let blocked = context.block_on(crate::test_support::on_runtime(async move {
            puts(&server).await
        }));
        assert_eq!(blocked.len(), 2);
        assert_eq!(blocked[0]["default_action"], "block");

        // The homeserver now holds what Breve wrote.
        let written = blocked[0].clone();
        let (server, client) =
            context.block_on(crate::test_support::on_runtime(homeserver(written)));
        parent_lock::hold(None);
        context.block_on(write_rules(client, false));
        assert!(parental_rules_users().is_empty());
        let restored = context.block_on(crate::test_support::on_runtime(async move {
            puts(&server).await
        }));
        assert_eq!(restored, [theirs.clone(), theirs]);
    }

    #[test]
    fn unread_limits_keep_rules() {
        if !crate::test_support::use_build_schema() {
            return;
        }
        let _dirs = crate::test_support::isolate_user_dirs();
        crate::matrix::set_session_active(true);
        let context = glib::MainContext::new();
        let (server, client) = context.block_on(crate::test_support::on_runtime(homeserver(
            serde_json::json!({ "io.github.ceearrbee.Breve.earlier": {} }),
        )));
        let user = client.user_id().expect("signed in").to_string();
        set_parental_rules_user(&user, true);
        parent_lock::hold_unread();
        context.block_on(write_rules(client, false));
        assert_eq!(parental_rules_users(), [user]);
        let sent = context.block_on(crate::test_support::on_runtime(async move {
            puts(&server).await
        }));
        assert!(sent.is_empty(), "{sent:?}");
    }
}
