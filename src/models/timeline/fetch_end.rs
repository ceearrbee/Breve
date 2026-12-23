#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FetchEnd {
    Retry,
    Undecodable,
    Failed,
}

/// A deferral wins over undecodable bytes, as the deferred file can still be a picture.
pub(super) fn fetch_end(undecodable: bool, deferred: bool) -> FetchEnd {
    if deferred {
        FetchEnd::Retry
    } else if undecodable {
        FetchEnd::Undecodable
    } else {
        FetchEnd::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deferral_wins_over_undecodable_bytes() {
        assert_eq!(fetch_end(true, true), FetchEnd::Retry);
        assert_eq!(fetch_end(false, true), FetchEnd::Retry);
        assert_eq!(fetch_end(true, false), FetchEnd::Undecodable);
        assert_eq!(fetch_end(false, false), FetchEnd::Failed);
    }
}
