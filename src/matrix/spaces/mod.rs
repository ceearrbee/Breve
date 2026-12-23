use std::collections::{BTreeMap, HashMap, HashSet};

use matrix_sdk::deserialized_responses::SyncOrStrippedState;
use matrix_sdk::ruma::events::space::child::SpaceChildEventContent;
use matrix_sdk::ruma::events::space::parent::SpaceParentEventContent;
use matrix_sdk::ruma::events::{StateEventType, SyncStateEvent};
use matrix_sdk::ruma::{OwnedRoomId, OwnedServerName, RoomId};
use matrix_sdk::{Client, Room};

mod add;
mod graph;
mod join_all;
mod manage;
mod order;
mod overview;
mod parents;
mod public;
mod targets;

pub(crate) use add::{add_rooms_to_space, space_candidates, SpaceCandidate};
pub(crate) use graph::{
    ancestor_ids, bulk_room_ids, child_ids, descendant_ids, joined_children_elsewhere,
};
use graph::{child_links, read_child_links};
pub(crate) use join_all::{join_all as join_all_children, leave_all, ChildJoin, JoinCount};
pub(crate) use manage::{ban_in_rooms, can_ban_in_any, joined_rooms, manage_facts, BanOutcome};
pub(crate) use order::set_child_orders;
pub(crate) use overview::{overview, ChildSummary, SpaceOverview, HIERARCHY_PAGES};
pub(crate) use parents::{
    carry_into_spaces, declared_parent_ids, room_spaces, set_main_space, RoomSpace, RoomSpaces,
};
pub(crate) use public::{public_hierarchy, HierarchyPage};
pub(crate) use targets::forward_targets;

// A link needs a non-empty `via` list, so an empty route takes `fallback_servers`.
async fn link_servers(room: &Room) -> Vec<OwnedServerName> {
    match room.route().await {
        Ok(servers) if !servers.is_empty() => servers,
        Ok(_) => fallback_servers(room.room_id(), &room.client()),
        Err(error) => {
            tracing::warn!(%error, "no route to room; using its own server");
            fallback_servers(room.room_id(), &room.client())
        }
    }
}

fn fallback_servers(room_id: &RoomId, client: &Client) -> Vec<OwnedServerName> {
    let mut servers: Vec<OwnedServerName> = Vec::new();
    if let Some(server) = room_id.server_name() {
        servers.push(server.to_owned());
    }
    if let Some(own) = client.user_id().map(|user| user.server_name().to_owned()) {
        if !servers.contains(&own) {
            servers.push(own);
        }
    }
    servers
}

fn order_by_name(ids: &mut [String], names: &HashMap<String, String>) {
    ids.sort_by_cached_key(|id| {
        let name = names.get(id).unwrap_or(id);
        (crate::support::casefold::key(name), id.clone())
    });
}

// Children with an `order` key come first, by code point as the spec says.
fn order_children(
    ids: &mut [String],
    names: &HashMap<String, String>,
    orders: &HashMap<String, String>,
) {
    ids.sort_by_cached_key(|id| {
        let name = names.get(id).unwrap_or(id);
        let order = orders.get(id).cloned();
        (
            order.is_none(),
            order,
            crate::support::casefold::key(name),
            id.clone(),
        )
    });
}

/// Returns `(room_id, depth)`. Orphans and cycles sit at depth 0. The SDK `SpaceService` graph
/// isn't used: it is private, trusts `m.space.parent` without checking power, and keeps removed
/// children (empty `via`).
pub(crate) async fn space_hierarchy(client: &Client) -> Vec<(String, usize)> {
    let spaces: Vec<Room> = client
        .joined_rooms()
        .into_iter()
        .filter(|room| room.is_space())
        .collect();
    let space_ids: HashSet<String> = spaces.iter().map(|r| r.room_id().to_string()).collect();
    // Read each name once: the room list answers a name only after a walk.
    let names: HashMap<String, String> = spaces
        .iter()
        .filter_map(|room| {
            let name = room.cached_display_name()?;
            Some((
                room.room_id().to_string(),
                super::clean_name(&name.to_string()),
            ))
        })
        .collect();

    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut has_parent: HashSet<String> = HashSet::new();
    for space in &spaces {
        let links = child_links(space).await;
        let mut kids: Vec<String> = links
            .keys()
            .filter(|id| space_ids.contains(*id))
            .cloned()
            .collect();
        let orders: HashMap<String, String> = links
            .into_iter()
            .filter_map(|(id, order)| Some((id, order?)))
            .collect();
        order_children(&mut kids, &names, &orders);
        has_parent.extend(kids.iter().cloned());
        children.insert(space.room_id().to_string(), kids);
    }

    let mut roots: Vec<String> = space_ids
        .iter()
        .filter(|id| !has_parent.contains(*id))
        .cloned()
        .collect();
    order_by_name(&mut roots, &names);

    let mut out: Vec<(String, usize)> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut stack: Vec<(String, usize)> = roots.into_iter().rev().map(|id| (id, 0)).collect();
    while let Some((id, depth)) = stack.pop() {
        if !visited.insert(id.clone()) {
            continue; // guard cycles / multi-parent
        }
        if let Some(kids) = children.get(&id) {
            stack.extend(kids.iter().rev().map(|kid| (kid.clone(), depth + 1)));
        }
        out.push((id, depth));
    }
    for id in &space_ids {
        if !visited.contains(id) {
            out.push((id.clone(), 0));
        }
    }
    out
}

pub(crate) fn joined_spaces_named(client: &Client) -> Vec<(String, String)> {
    let mut spaces: Vec<(String, String)> = client
        .joined_rooms()
        .into_iter()
        .filter(|room| room.is_space())
        .map(|room| {
            let id = room.room_id().to_string();
            let name = crate::matrix::room_label(&room);
            (id, name)
        })
        .collect();
    spaces.sort_by_cached_key(|(_, name)| crate::support::casefold::key(name));
    spaces
}

/// `holds` means the space lists `room` as a child.
pub(crate) async fn spaces_holding(room: &Room) -> Vec<(OwnedRoomId, String, bool)> {
    let client = room.client();
    let mut out = Vec::new();
    for (id, name) in joined_spaces_named(&client) {
        let Ok(id) = OwnedRoomId::try_from(id) else {
            continue;
        };
        let Some(space) = client.get_room(&id) else {
            continue;
        };
        let holds = child_ids(&space).await.contains(room.room_id().as_str());
        out.push((id, name, holds));
    }
    out
}

/// The SDK's `editable_spaces` checks the same but needs a whole `SpaceService` graph and task.
pub(crate) async fn manageable_spaces(client: &Client) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (id, name) in joined_spaces_named(client) {
        if let Some(space) = crate::matrix::room_by_id(client, &id) {
            if can_manage_space(&space).await {
                out.push((id, name));
            }
        }
    }
    out
}

pub(crate) async fn spaces_that_can_take(room: &Room) -> Vec<(String, String)> {
    let client = room.client();
    let own = room.room_id().to_string();
    let under = if room.is_space() {
        descendant_ids(room).await
    } else {
        HashSet::new()
    };
    let mut out = Vec::new();
    for (id, name) in manageable_spaces(&client).await {
        if id == own || under.contains(&id) {
            continue;
        }
        let space = crate::matrix::room_by_id(&client, &id);
        if let Some(space) = space {
            if !child_ids(&space).await.contains(&own) {
                out.push((id, name));
            }
        }
    }
    out
}

/// Needs state power in both rooms. The SDK's `add_child_to_space` can send an empty `via` before
/// members load, which removes the room.
pub(crate) async fn add_room_to_space(
    client: &Client,
    space_id: &RoomId,
    room_id: &RoomId,
) -> Result<(), matrix_sdk::Error> {
    add_room_like(client, space_id, room_id, room_id).await
}

pub(crate) async fn add_to_space_synced(
    client: &Client,
    space_id: &RoomId,
    room_id: &RoomId,
) -> Result<(), matrix_sdk::Error> {
    let space = client
        .get_room(space_id)
        .ok_or(matrix_sdk::Error::InsufficientData)?;
    let updates = space.subscribe_to_updates();
    add_room_to_space(client, space_id, room_id).await?;
    until_echo(updates, ECHO_WAIT, || async {
        !child_ids(&space).await.contains(room_id.as_str())
    })
    .await;
    Ok(())
}

pub(super) async fn add_room_like(
    client: &Client,
    space_id: &RoomId,
    room_id: &RoomId,
    like: &RoomId,
) -> Result<(), matrix_sdk::Error> {
    let space = client
        .get_room(space_id)
        .ok_or_else(|| matrix_sdk::Error::InsufficientData)?;
    let child = client
        .get_room(room_id)
        .ok_or_else(|| matrix_sdk::Error::InsufficientData)?;

    let held = match super::state_fetch::fetch_key::<SpaceChildEventContent>(&space, like.as_str())
        .await
    {
        super::state_fetch::Fetched::Present(content) => Some(content),
        // An upgrade then removes the old child. An unread order and star would be lost.
        super::state_fetch::Fetched::Unknown if like != room_id => {
            return Err(matrix_sdk::Error::InsufficientData);
        }
        _ => None,
    };
    let child_content = with_servers(held, link_servers(&child).await);
    space
        .send_state_event_for_key(room_id, child_content)
        .await?;

    // The parent link is optional in the spec, and a space manager need not manage the room.
    let held_parent =
        super::state_fetch::fetch_key::<SpaceParentEventContent>(&child, space_id.as_str()).await;
    let mut parent_content = SpaceParentEventContent::new(link_servers(&space).await);
    match held_parent {
        super::state_fetch::Fetched::Present(held) => {
            parent_content.canonical = held.canonical && !held.via.is_empty();
        }
        super::state_fetch::Fetched::Absent => {}
        // A write now could clear a mark that the read did not see.
        super::state_fetch::Fetched::Unknown => {
            tracing::debug!("parent link unknown; left as it is");
            return Ok(());
        }
    }
    if let Err(error) = child
        .send_state_event_for_key(space_id, parent_content)
        .await
    {
        tracing::warn!(%error, "room in space but has no link back");
    }
    Ok(())
}

/// Not the SDK call: it writes nothing for a child the store doesn't hold yet, and it fails the
/// whole removal when only the optional link back fails.
pub(crate) async fn remove_room_from_space(
    client: &Client,
    space_id: &RoomId,
    room_id: &RoomId,
) -> Result<(), String> {
    let space = client
        .get_room(space_id)
        .ok_or_else(|| "the space is not on this device".to_owned())?;
    let updates = space.subscribe_to_updates();
    // Send `{}`: a redaction would drop out of state resolution (matrix-spec issue 2252).
    space
        .send_state_event_raw("m.space.child", room_id.as_str(), serde_json::json!({}))
        .await
        .map_err(|error| crate::domain::error_text::Failure::from(error).to_string())?;
    // The page reloads from the store next, which still lists the child until the sync echo.
    until_echo(updates, ECHO_WAIT, || async {
        child_ids(&space).await.contains(room_id.as_str())
    })
    .await;
    if let Some(child) = client.get_room(room_id) {
        let can = child
            .power_levels_or_default()
            .await
            .user_can_send_state(child.own_user_id(), StateEventType::SpaceParent);
        let linked = matches!(
            child
                .get_state_event_static_for_key::<SpaceParentEventContent, _>(space_id)
                .await,
            Ok(Some(_))
        );
        if can && linked {
            let updates = child.subscribe_to_updates();
            match child
                .send_state_event_raw("m.space.parent", space_id.as_str(), serde_json::json!({}))
                .await
            {
                Ok(_) => {
                    until_echo(updates, ECHO_WAIT, || async {
                        parents::declared_parents(&child)
                            .await
                            .contains_key(space_id.as_str())
                    })
                    .await;
                }
                Err(error) => {
                    tracing::warn!(%error, "room left space but still has link back");
                }
            }
        }
    }
    Ok(())
}

const ECHO_WAIT: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(200)
} else {
    std::time::Duration::from_secs(10)
};

async fn until_echo<F, Fut>(
    mut updates: tokio::sync::broadcast::Receiver<matrix_sdk::sync::RoomUpdate>,
    limit: std::time::Duration,
    waiting: F,
) where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let gone = async {
        while waiting().await {
            if let Err(tokio::sync::broadcast::error::RecvError::Closed) = updates.recv().await {
                return;
            }
        }
    };
    if tokio::time::timeout(limit, gone).await.is_err() {
        tracing::debug!("no sync echo of space link change; page reads old state");
    }
}

async fn suggested_children(space: &Room) -> HashSet<String> {
    let Ok(events) = space
        .get_state_events_static::<SpaceChildEventContent>()
        .await
    else {
        return HashSet::new();
    };
    events
        .into_iter()
        .filter_map(|raw| match raw.deserialize() {
            Ok(SyncOrStrippedState::Sync(SyncStateEvent::Original(event)))
                if event.content.suggested && !event.content.via.is_empty() =>
            {
                Some(event.state_key.to_string())
            }
            _ => None,
        })
        .collect()
}

pub(crate) async fn set_child_suggested(
    space: &Room,
    child: &RoomId,
    suggested: bool,
) -> Result<(), crate::matrix::RoomSettingsError> {
    // Read from the homeserver: the store lags a recent move, and its order would undo it.
    let mut content = match super::state_fetch::fetch_key::<SpaceChildEventContent>(
        space,
        child.as_str(),
    )
    .await
    {
        super::state_fetch::Fetched::Present(content) if !content.via.is_empty() => content,
        // An absent or empty event is a removal, and a stale row must not undo it.
        super::state_fetch::Fetched::Present(_) | super::state_fetch::Fetched::Absent => {
            return Err(crate::matrix::RoomSettingsError::Changed)
        }
        super::state_fetch::Fetched::Unknown => {
            return Err(matrix_sdk::Error::InsufficientData.into())
        }
    };
    content.suggested = suggested;
    space.send_state_event_for_key(child, content).await?;
    Ok(())
}

fn with_servers(
    held: Option<SpaceChildEventContent>,
    via: Vec<OwnedServerName>,
) -> SpaceChildEventContent {
    match held.filter(|held| !held.via.is_empty()) {
        Some(mut held) => {
            held.via = via;
            held
        }
        None => SpaceChildEventContent::new(via),
    }
}

async fn can_manage_space(space: &Room) -> bool {
    space
        .power_levels_or_default()
        .await
        .user_can_send_state(space.own_user_id(), StateEventType::SpaceChild)
}

pub(crate) async fn joined_rooms_named(client: &Client) -> Vec<(String, String)> {
    let mut rooms: Vec<(String, String)> = client
        .joined_rooms()
        .into_iter()
        .map(|room| {
            let id = room.room_id().to_string();
            let name = crate::matrix::room_label(&room);
            (id, name)
        })
        .collect();
    rooms.sort_by_cached_key(|(_, name)| crate::support::casefold::key(name));
    rooms
}

// A bare room ID doesn't resolve, and in room version 12 it names no server.
async fn child_servers(
    space: &Room,
    room_id: &RoomId,
    hint: &[OwnedServerName],
) -> Result<Vec<OwnedServerName>, matrix_sdk::Error> {
    let named = space
        .get_state_event_static_for_key::<SpaceChildEventContent, _>(room_id)
        .await?
        .and_then(|raw| raw.deserialize().ok())
        .and_then(|event| match event {
            SyncOrStrippedState::Sync(SyncStateEvent::Original(event)) => Some(event.content.via),
            SyncOrStrippedState::Stripped(event) => event.content.via,
            SyncOrStrippedState::Sync(SyncStateEvent::Redacted(_)) => None,
        })
        .unwrap_or_default();
    let mut via: Vec<OwnedServerName> = Vec::new();
    for server in named
        .into_iter()
        .chain(hint.iter().cloned())
        .chain(fallback_servers(room_id, &space.client()))
    {
        if !via.contains(&server) {
            via.push(server);
        }
    }
    Ok(via)
}

pub(crate) async fn join_space_child(
    space: &Room,
    room_id: &RoomId,
    hint: &[OwnedServerName],
) -> Result<(), matrix_sdk::Error> {
    let via = child_servers(space, room_id, hint).await?;
    space
        .client()
        .join_room_by_id_or_alias(room_id.into(), &via)
        .await?;
    Ok(())
}

pub(crate) async fn knock_space_child(
    space: &Room,
    room_id: &str,
    hint: &[OwnedServerName],
    reason: Option<String>,
) -> Result<(), matrix_sdk::Error> {
    let parsed = RoomId::parse(room_id).map_err(|_| matrix_sdk::Error::InsufficientData)?;
    let via = child_servers(space, &parsed, hint).await?;
    space.client().knock(parsed.into(), reason, via).await?;
    Ok(())
}

/// A room joined a moment ago has no create event until the next sync. Returns false if no type
/// arrived within `limit`.
pub(crate) async fn is_space_once_known(room: &Room, limit: std::time::Duration) -> bool {
    let mut info = room.subscribe_info();
    let known = async {
        while room.create_content().is_none() {
            if info.next().await.is_none() {
                return;
            }
        }
    };
    let _ = tokio::time::timeout(limit, known).await;
    room.is_space()
}

fn settle_children<S>(
    local: Result<HashSet<String>, String>,
    listed: Result<HashMap<String, S>, String>,
) -> Result<(HashSet<String>, HashMap<String, S>), String> {
    match listed {
        Ok(summaries) => {
            let mut ids = local.unwrap_or_default();
            ids.extend(summaries.keys().cloned());
            Ok((ids, summaries))
        }
        Err(error) => match local {
            Ok(ids) if !ids.is_empty() => Ok((ids, HashMap::new())),
            _ => Err(error),
        },
    }
}

/// Most clients write only the child side.
pub(crate) fn invert_child_map(
    space_children: &HashMap<String, HashSet<String>>,
) -> HashMap<String, Vec<String>> {
    let mut inverted: HashMap<String, Vec<String>> = HashMap::new();
    for (space_id, children) in space_children {
        for room_id in children {
            inverted
                .entry(room_id.clone())
                .or_default()
                .push(space_id.clone());
        }
    }
    for parents in inverted.values_mut() {
        parents.sort();
        parents.dedup();
    }
    inverted
}

pub(crate) fn primary_parent(
    declared_parents: &HashSet<String>,
    inverted: &[String],
    joined_spaces: &HashSet<String>,
) -> Option<String> {
    let mut declared: Vec<&String> = declared_parents
        .iter()
        .filter(|id| joined_spaces.contains(*id))
        .collect();
    declared.sort();
    if let Some(id) = declared.first() {
        return Some((*id).clone());
    }
    inverted
        .iter()
        .find(|id| joined_spaces.contains(*id))
        .cloned()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod sdk_tests;
