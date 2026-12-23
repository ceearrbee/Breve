#[cfg(feature = "web-embed")]
use super::keys::WIDGET_STRIP_HEIGHTS;
use super::keys::{
    DIRECTORY_LISTINGS_OFF, DIRECTORY_LOOKED_AT, GIF_CONSENTS, WIDGET_HOSTS_ALLOWED,
};
use super::SETTINGS;

pub(crate) fn set_directory_listing(server: &str, on: bool) {
    let next =
        crate::domain::directory_servers::set_listing(&DIRECTORY_LISTINGS_OFF.get(), server, on);
    DIRECTORY_LISTINGS_OFF.set(&next);
}

pub(crate) fn directory_looked_at() -> Vec<String> {
    crate::domain::directory::looked_at::clean(
        &SETTINGS.with(|s| s.strv_or_empty(DIRECTORY_LOOKED_AT)),
    )
}

pub(crate) fn remember_directory_room(entry: &crate::domain::directory::looked_at::Looked) {
    let next = crate::domain::directory::looked_at::remember(&directory_looked_at(), entry);
    SETTINGS.with(|s| s.set_strv(DIRECTORY_LOOKED_AT, &next));
}

pub(crate) fn add_gif_consent(id: &str) {
    let mut ids = GIF_CONSENTS.get();
    if ids.iter().any(|kept| kept == id) {
        return;
    }
    ids.push(id.to_owned());
    GIF_CONSENTS.set(&ids);
}

pub(crate) fn widget_host_is_allowed(host: &str) -> bool {
    WIDGET_HOSTS_ALLOWED.get().iter().any(|kept| kept == host)
}

pub(crate) fn allow_widget_host(host: &str) {
    let mut hosts = WIDGET_HOSTS_ALLOWED.get();
    if hosts.iter().any(|kept| kept == host) {
        return;
    }
    hosts.push(host.to_owned());
    WIDGET_HOSTS_ALLOWED.set(&hosts);
}

#[cfg(feature = "web-embed")]
pub(crate) fn widget_strip_height(room_id: &str) -> Option<u32> {
    let entries = SETTINGS.with(|s| s.strv_or_empty(WIDGET_STRIP_HEIGHTS));
    strip_height_in(&entries, room_id)
}

#[cfg(feature = "web-embed")]
pub(crate) fn set_widget_strip_height(room_id: &str, percent: u32) {
    let entries = SETTINGS.with(|s| s.strv_or_empty(WIDGET_STRIP_HEIGHTS));
    let entries = with_strip_height(entries, room_id, percent);
    SETTINGS.with(|s| s.set_strv(WIDGET_STRIP_HEIGHTS, &entries));
}

#[cfg(any(test, feature = "web-embed"))]
fn strip_height_in(entries: &[String], room_id: &str) -> Option<u32> {
    entries.iter().find_map(|entry| {
        let (room, percent) = entry.rsplit_once(' ')?;
        (room == room_id).then(|| percent.parse().ok()).flatten()
    })
}

#[cfg(any(test, feature = "web-embed"))]
fn with_strip_height(mut entries: Vec<String>, room_id: &str, percent: u32) -> Vec<String> {
    entries.retain(|entry| {
        entry
            .rsplit_once(' ')
            .is_none_or(|(room, _)| room != room_id)
    });
    entries.push(format!("{room_id} {percent}"));
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_height_kept_per_room() {
        let entries = with_strip_height(Vec::new(), "!a:example.org", 40);
        let entries = with_strip_height(entries, "!b:example.org", 20);
        let entries = with_strip_height(entries, "!a:example.org", 55);
        assert_eq!(strip_height_in(&entries, "!a:example.org"), Some(55));
        assert_eq!(strip_height_in(&entries, "!b:example.org"), Some(20));
        assert_eq!(strip_height_in(&entries, "!c:example.org"), None);
        assert_eq!(entries.len(), 2);
        assert_eq!(
            strip_height_in(&["!a:example.org big".to_owned()], "!a:example.org"),
            None
        );
    }
}
