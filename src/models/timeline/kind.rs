#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, glib::Enum)]
#[enum_type(name = "BreveItemKind")]
pub enum ItemKind {
    #[default]
    Message,
    DateDivider,
    Redacted,
    UnableToDecrypt,
    Other,
    TimelineStart,
    State,
    Technical,
    Poll,
    /// `timestamp` holds the label.
    UnreadDivider,
}

impl ItemKind {
    pub(crate) const fn renders_content(self) -> bool {
        matches!(self, Self::Message)
    }

    pub(crate) const fn can_show_an_avatar(self) -> bool {
        matches!(self, Self::Message | Self::State | Self::Technical)
    }
}
