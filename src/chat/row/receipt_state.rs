use std::cell::{Cell, RefCell};

#[derive(Default)]
pub(crate) struct ReceiptState {
    pub(crate) slots: Cell<usize>,
    keys: RefCell<Option<Vec<String>>>,
    // Linking two accounts changes the avatars, not the receipt IDs, hence this generation.
    generation: Cell<u64>,
}

impl ReceiptState {
    pub(crate) fn is_showing(&self, receipts: &[String], generation: u64) -> bool {
        self.keys.borrow().as_deref() == Some(receipts) && self.generation.get() == generation
    }

    pub(crate) fn record(&self, receipts: &[String], generation: u64) {
        self.keys.replace(Some(receipts.to_vec()));
        self.generation.set(generation);
    }
}

#[cfg(test)]
mod tests {
    use super::ReceiptState;

    #[test]
    fn new_row_shows_no_receipts() {
        let state = ReceiptState::default();
        assert!(!state.is_showing(&[], 0));
        assert!(!state.is_showing(&["@alice:example.org".into()], 0));
    }

    #[test]
    fn receipt_state_shows_until_change() {
        let state = ReceiptState::default();
        let ids = vec![
            "@alice:example.org".to_owned(),
            "@bob:example.org".to_owned(),
        ];
        state.record(&ids, 3);
        assert!(state.is_showing(&ids, 3));
        assert!(!state.is_showing(&ids, 4));
        assert!(!state.is_showing(&ids[..1], 3));
        assert!(!state.is_showing(&["@bob:example.org".into(), "@alice:example.org".into()], 3));
        state.record(&[], 4);
        assert!(state.is_showing(&[], 4));
    }
}
