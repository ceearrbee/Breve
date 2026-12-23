//! Each is keyed by a room or user ID alone, so without a reset at sign-out the next account would
//! read the previous account's answers.

/// Widget state also bumps a generation, so a plain [`crate::support::session_scope`] store can't
/// hold it.
pub(crate) fn forget_session_memos() {
    super::widgets::cache::forget_all();
    super::dehydrated::forget_renewal();
}
