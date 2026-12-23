#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Title {
    Tabs,
    Name,
}

/// `tabs_shown` is false for one tab or a hidden strip.
pub(crate) fn title(top: bool, tabs_shown: bool, home: bool) -> Title {
    if top && tabs_shown && !home {
        Title::Tabs
    } else {
        Title::Name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_only_top_no_home() {
        assert_eq!(title(true, true, false), Title::Tabs);
        for (top, shown, home) in [
            (false, true, false),
            (true, false, false),
            (true, true, true),
            (false, false, true),
        ] {
            assert_eq!(title(top, shown, home), Title::Name, "{top} {shown} {home}");
        }
    }
}
