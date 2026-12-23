//! A room the account doesn't hold asks first, on the sheet before a join.

use crate::domain::directory::Membership;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    Open,
    Sheet,
}

/// `held` is `None` for a room the store doesn't know.
pub(crate) fn route(held: Option<Membership>) -> Route {
    match held {
        Some(Membership::Join | Membership::Invite) => Route::Open,
        Some(Membership::Knock | Membership::Leave | Membership::Ban) | None => Route::Sheet,
    }
}

#[cfg(test)]
mod tests {
    use super::{route, Route};
    use crate::domain::directory::Membership;

    #[test]
    fn only_joined_or_invited_opens() {
        for (held, to) in [
            (Some(Membership::Join), Route::Open),
            (Some(Membership::Invite), Route::Open),
            (None, Route::Sheet),
            (Some(Membership::Leave), Route::Sheet),
            (Some(Membership::Ban), Route::Sheet),
            (Some(Membership::Knock), Route::Sheet),
        ] {
            assert_eq!(route(held), to, "{held:?}");
        }
    }
}
