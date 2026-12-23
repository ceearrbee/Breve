//! The icon and word sit in the content column: dimming alone is no cue, and the header can be
//! hidden.

use super::*;
use crate::support::widgets::SetClass;

const NOTICE_CLASS: &str = "notice";

impl ChatRow {
    pub(in crate::chat) fn show_notice(&self, notice: bool) {
        let imp = self.imp();
        imp.body_label.set_class(NOTICE_CLASS, notice);
        imp.notice_mark.set_visible(notice);
    }
}
