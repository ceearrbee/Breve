use super::*;

impl ChatView {
    /// `None` leaves the tip unmarked, so it comes back.
    pub(crate) fn tip_target(&self, id: crate::onboarding::state::TipId) -> Option<gtk::Widget> {
        use crate::onboarding::state::TipId;
        let widget: gtk::Widget = match id {
            TipId::RoomOpened | TipId::EncryptedRoom | TipId::SendFailed | TipId::DraftKept => {
                self.imp().message_entry.get().upcast()
            }
            TipId::ThreadOpened => self
                .ancestor(crate::room_tab::RoomTab::static_type())
                .and_downcast::<crate::room_tab::RoomTab>()?
                .panel_button()
                .upcast(),
            TipId::LongRoom => self
                .ancestor(crate::room_tab::RoomTab::static_type())
                .and_downcast::<crate::room_tab::RoomTab>()?
                .tools_button()
                .upcast(),
            _ => return None,
        };
        (widget.is_mapped() && widget.width() > 0).then_some(widget)
    }

    pub(crate) fn onboarding_target(
        &self,
        step: crate::onboarding::eligibility::CoachStep,
    ) -> Option<gtk::Widget> {
        use crate::onboarding::eligibility::CoachStep;
        let widget: gtk::Widget = match step {
            CoachStep::ExpressionButton => self.imp().expression_button.get().upcast(),
            CoachStep::Composer => self.imp().composer_bar.get().upcast(),
            CoachStep::RoomSearch | CoachStep::PanelsButton | CoachStep::RoomMenu => self
                .ancestor(crate::room_tab::RoomTab::static_type())
                .and_downcast::<crate::room_tab::RoomTab>()?
                .bar_button(step)?,
            _ => return None,
        };
        (widget.is_mapped() && widget.width() > 0).then_some(widget)
    }
}
