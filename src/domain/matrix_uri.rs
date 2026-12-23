use matrix_sdk::ruma::matrix_uri::MatrixId;
use matrix_sdk::ruma::{
    MatrixToUri, MatrixUri, OwnedEventId, OwnedRoomAliasId, OwnedRoomId, OwnedRoomOrAliasId,
    OwnedServerName, OwnedUserId, RoomAliasId, RoomId,
};

/// A Markdown link starting with it is a user or room mention.
pub(crate) const MATRIX_TO: &str = "https://matrix.to/#/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Room(OwnedRoomId),
    Alias(OwnedRoomAliasId),
    User(OwnedUserId),
    Event(OwnedRoomId, OwnedEventId),
}

pub(crate) fn parse(uri: &str) -> Option<Target> {
    let uri = uri.trim();
    let id = if let Ok(address) = MatrixUri::parse(uri) {
        address.id().clone()
    } else {
        MatrixToUri::parse(uri).ok()?.id().clone()
    };
    reduce(&id)
}

pub(crate) fn join_target(text: &str) -> Option<(OwnedRoomOrAliasId, Vec<OwnedServerName>)> {
    let text = text.trim();
    if let Ok(id) = OwnedRoomOrAliasId::try_from(text) {
        return Some((id, Vec::new()));
    }
    let (id, via) = if let Ok(address) = MatrixUri::parse(text) {
        (address.id().clone(), address.via().to_vec())
    } else {
        let link = MatrixToUri::parse(text).ok()?;
        (link.id().clone(), link.via().to_vec())
    };
    let room = match reduce(&id)? {
        Target::Room(room) | Target::Event(room, _) => OwnedRoomOrAliasId::from(room),
        Target::Alias(alias) => OwnedRoomOrAliasId::from(alias),
        Target::User(_) => return None,
    };
    Some((room, via))
}

/// Every word after the room must be a server name. These add to the link's servers.
pub(crate) fn join_args(text: &str) -> Option<(OwnedRoomOrAliasId, Vec<OwnedServerName>)> {
    let mut words = text.split_whitespace();
    let (room, mut via) = join_target(words.next()?)?;
    for word in words {
        let server = OwnedServerName::try_from(word).ok()?;
        if !via.contains(&server) {
            via.push(server);
        }
    }
    Some((room, via))
}

/// A room ID needs servers to route through.
pub(crate) fn invite_link(
    alias: Option<&RoomAliasId>,
    room_id: &RoomId,
    via: &[OwnedServerName],
) -> String {
    match alias {
        Some(alias) => alias.matrix_to_uri().to_string(),
        None => room_id.matrix_to_uri_via(via.iter().cloned()).to_string(),
    }
}

// A permalink by alias opens the room without the event.
fn reduce(id: &MatrixId) -> Option<Target> {
    match id {
        MatrixId::Room(room) => Some(Target::Room(room.clone())),
        MatrixId::RoomAlias(alias) => Some(Target::Alias(alias.clone())),
        MatrixId::User(user) => Some(Target::User(user.clone())),
        MatrixId::Event(room_or_alias, event) => {
            if room_or_alias.is_room_id() {
                let room = RoomId::parse(room_or_alias.as_str()).ok()?;
                Some(Target::Event(room, event.clone()))
            } else {
                RoomAliasId::parse(room_or_alias.as_str())
                    .ok()
                    .map(Target::Alias)
            }
        }
        // Ruma marks this enum non-exhaustive.
        _ => None,
    }
}

pub(crate) fn localpart(mxid: &str) -> &str {
    let bare = mxid.strip_prefix('@').unwrap_or(mxid);
    bare.split_once(':').map_or(bare, |(local, _)| local)
}

#[cfg(test)]
mod tests {
    use super::{join_args, parse, Target};

    #[test]
    fn invite_link_alias_or_id() {
        use matrix_sdk::ruma::{room_alias_id, room_id, server_name};
        let room = room_id!("!abc:example.org");
        assert_eq!(
            super::invite_link(Some(room_alias_id!("#trip:example.org")), room, &[]),
            "https://matrix.to/#/%23trip:example.org"
        );
        let link = super::invite_link(None, room, &[server_name!("example.org").to_owned()]);
        assert!(
            link.starts_with("https://matrix.to/#/!abc:example.org"),
            "{link}"
        );
        assert!(link.contains("via=example.org"), "{link}");
    }

    #[test]
    fn join_args_read_room_servers() {
        let (room, via) = join_args("#trip:example.org one.example two.example").expect("a room");
        assert_eq!(room.as_str(), "#trip:example.org");
        let via: Vec<&str> = via.iter().map(|server| server.as_str()).collect();
        assert_eq!(via, ["one.example", "two.example"]);
        let (_, via) = join_args(
            "https://matrix.to/#/!abc:example.org?via=example.org one.example example.org",
        )
        .expect("a link");
        let via: Vec<&str> = via.iter().map(|server| server.as_str()).collect();
        assert_eq!(
            via,
            ["example.org", "one.example"],
            "via servers deduplicated"
        );
        assert!(join_args("#trip:example.org not a server!").is_none());
        assert!(
            join_args("@alice:example.org").is_none(),
            "user ID rejected"
        );
        assert!(join_args("   ").is_none());
    }

    #[test]
    fn unopenable_address_gives_none() {
        for address in [
            "https://example.org/page",
            "https://example.org/hello",
            "https://matrix.org/ecosystem/",
            "mailto:a@example.org",
            "",
            "matrix:",
            "https://matrix.to/#/not-an-id",
        ] {
            assert_eq!(parse(address), None, "{address}");
        }
    }

    #[test]
    fn join_takes_bare_address_link() {
        use super::join_target;
        let (id, via) = join_target(" #breve:mozilla.org ").expect("an alias");
        assert_eq!(id.as_str(), "#breve:mozilla.org");
        assert!(via.is_empty());
        let (id, via) =
            join_target("https://matrix.to/#/!abc:example.org?via=example.org").expect("a room");
        assert_eq!(id.as_str(), "!abc:example.org");
        assert_eq!(via.len(), 1);
        let (id, _) = join_target("https://matrix.to/#/%23breve:mozilla.org").expect("an alias");
        assert_eq!(id.as_str(), "#breve:mozilla.org");
        let (id, _) = join_target("matrix:r/breve:mozilla.org").expect("an alias");
        assert_eq!(id.as_str(), "#breve:mozilla.org");
    }

    #[test]
    fn join_rejects_person_plain_text() {
        use super::join_target;
        assert!(join_target("https://matrix.to/#/@bob:example.org").is_none());
        assert!(join_target("breve").is_none());
        assert!(join_target("").is_none());
    }

    #[test]
    fn matrix_to_link_names_room() {
        let out = parse("https://matrix.to/#/!abc:example.org");
        assert_eq!(
            out,
            Some(Target::Room("!abc:example.org".try_into().unwrap()))
        );
    }

    #[test]
    fn matrix_to_link_names_alias() {
        let out = parse("https://matrix.to/#/%23breve:mozilla.org");
        assert_eq!(
            out,
            Some(Target::Alias("#breve:mozilla.org".try_into().unwrap()))
        );
    }

    #[test]
    fn matrix_to_link_names_person() {
        let out = parse("https://matrix.to/#/@bob:example.org");
        assert_eq!(
            out,
            Some(Target::User("@bob:example.org".try_into().unwrap()))
        );
    }

    #[test]
    fn permalink_names_room_and_event() {
        let link = "https://matrix.to/#/!abc:example.org/$event?via=example.org";
        assert_eq!(
            parse(link),
            Some(Target::Event(
                "!abc:example.org".try_into().unwrap(),
                "$event".try_into().unwrap()
            ))
        );
        let (room, via) = super::join_target(link).expect("a room");
        assert_eq!(room.as_str(), "!abc:example.org");
        assert_eq!(via.len(), 1);
        assert_eq!(
            parse("https://matrix.to/#/%23breve:mozilla.org/$event"),
            Some(Target::Alias("#breve:mozilla.org".try_into().unwrap()))
        );
    }

    #[test]
    fn matrix_scheme_names_room_alias() {
        assert_eq!(
            parse("matrix:roomid/abc:example.org"),
            Some(Target::Room("!abc:example.org".try_into().unwrap()))
        );
        assert_eq!(
            parse("matrix:r/breve:mozilla.org"),
            Some(Target::Alias("#breve:mozilla.org".try_into().unwrap()))
        );
    }

    #[test]
    fn matrix_scheme_names_person() {
        assert_eq!(
            parse("matrix:u/bob:example.org"),
            Some(Target::User("@bob:example.org".try_into().unwrap()))
        );
    }

    // GApplication delivers the URI as a GFile. A matrix.to link keeps its target in
    // the fragment, which the GFile must preserve.
    #[test]
    fn address_survives_gfile_round_trip() {
        for raw in [
            "https://matrix.to/#/!abc:example.org",
            "https://matrix.to/#/@bob:example.org",
            "matrix:r/breve:mozilla.org",
        ] {
            use gtk::gio::prelude::FileExt;
            let round_tripped = gtk::gio::File::for_uri(raw).uri();
            assert_eq!(parse(&round_tripped), parse(raw), "{raw} file form matches");
            assert!(parse(&round_tripped).is_some(), "{raw} reduced to nothing");
        }
    }

    #[test]
    fn surrounding_whitespace_is_ignored() {
        let out = parse("  https://matrix.to/#/!abc:example.org  ");
        assert_eq!(
            out,
            Some(Target::Room("!abc:example.org".try_into().unwrap()))
        );
    }
}
