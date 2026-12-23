//! `xgettext` reads only literals, and `po/meson.build` names [`N_`] as a keyword.

#[expect(
    non_snake_case,
    reason = "the gettext name of the marker, which xgettext reads"
)]
pub(crate) const fn N_(msgid: &'static str) -> &'static str {
    msgid
}

/// The gettext count is a `u32`, so a larger count takes the plural form. The name stays
/// `ngettext`, a keyword for extractors.
pub(crate) fn ngettext(
    one: &str,
    many: &str,
    count: impl TryInto<u32> + std::fmt::Display + Copy,
) -> String {
    let selector = count.try_into().unwrap_or(u32::MAX);
    gettextrs::ngettext(one, many, selector).replace("{n}", &count.to_string())
}

/// One pass never rescans a value, so a name that holds `{name}` stays as it is.
pub(crate) fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let tail = &rest[open..];
        if let Some((key, value)) = values.iter().find(|(key, _)| tail.starts_with(key)) {
            out.push_str(value);
            rest = &tail[key.len()..];
        } else {
            out.push('{');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    // An alias keeps xgettext from taking a test literal into the catalog.
    use super::ngettext as plural;

    #[test]
    fn count_selects_form() {
        assert_eq!(plural("{n} room", "{n} rooms", 1_u32), "1 room");
        assert_eq!(plural("{n} room", "{n} rooms", 2_usize), "2 rooms");
        assert_eq!(plural("{n} room", "{n} rooms", 0_i32), "0 rooms");
    }

    #[test]
    fn count_past_selector_is_plural() {
        assert_eq!(
            plural("{n} message", "{n} messages", u64::MAX),
            format!("{} messages", u64::MAX)
        );
    }

    #[test]
    fn no_count_form_unchanged() {
        assert_eq!(plural("one more", "more", 3_u32), "more");
    }
}
