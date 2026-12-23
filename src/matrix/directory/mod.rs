mod join;
mod networks;
mod search;

pub(crate) use crate::domain::directory::{Kind, PublicRoom};
pub(crate) use join::{join, knock, via_for, JoinFailure};
pub(crate) use networks::{networks, Network};
pub(crate) use search::search;

use matrix_sdk::ruma::OwnedServerName;

#[derive(Debug, thiserror::Error)]
pub(crate) enum DirectoryError {
    // A join URL names the alias, so the error text goes through `describe_http`.
    #[error("room directory request failed: {}", crate::support::net::describe_http(.0))]
    Http(#[from] matrix_sdk::HttpError),
    #[error("failed to join room: {}", crate::support::net::describe_sdk(.0))]
    Join(#[from] matrix_sdk::Error),
}

from_panicked!(DirectoryError, |panicked| Self::Join(panicked.into()));

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Query {
    /// An empty `term` browses every public room.
    pub term: String,
    pub kind: Kind,
    pub since: Option<String>,
    pub server: Option<OwnedServerName>,
    /// A bridged network's `instance_id`. `None` is Matrix.
    pub network: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PublicRoomsPage {
    pub rooms: Vec<PublicRoom>,
    /// Pass back as `since` for the next page. `None` means no more.
    pub next_batch: Option<String>,
    pub total_estimate: Option<u64>,
}
