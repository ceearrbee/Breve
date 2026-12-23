use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use super::item::FileObject;
use super::RoomFilesView;
use crate::matrix::FileKind;

pub(super) fn open(view: &RoomFilesView, item: &FileObject, button: &gtk::Button) {
    let Some(room) = view.imp().room.borrow().clone() else {
        button.set_sensitive(true);
        return;
    };
    let again = glib::clone!(
        #[weak]
        view,
        #[weak]
        item,
        #[weak]
        button,
        move || {
            button.set_sensitive(false);
            open(&view, &item, &button);
        }
    );
    if crate::chat::refuses_file(view.upcast_ref(), &room, item.file(), again) {
        button.set_sensitive(true);
        return;
    }
    if crate::matrix::media_preview::parent_hides_file(&room, item.file()) {
        item.show(&room);
    }
    let room_for_viewer = room.clone();
    let file = item.file();
    let (kind, name, source) = (file.kind, file.file_name.clone(), file.source.clone());
    let item = item.clone();
    // If another file took the panel during the download, nothing plays.
    let asked_in = view.imp().detail_preview.borrow().clone();

    glib::spawn_future_local(glib::clone!(
        #[weak]
        view,
        #[weak]
        button,
        async move {
            let bytes = crate::chat::download_media_bytes(room, source).await;
            async {
                let Ok(bytes) = bytes else {
                    crate::support::widgets::toast_near(
                        &view,
                        &gettext("Breve couldn't download this file"),
                    );
                    return;
                };
                match kind {
                    FileKind::Image | FileKind::Gif => {
                        match crate::models::decode_paintable(bytes).await {
                            Some(paintable) if item.file().event_id.is_some() => {
                                crate::chat::present_room_viewer(
                                    &view,
                                    room_for_viewer,
                                    crate::chat::ViewerStart {
                                        event_id: item.file().event_id.clone().unwrap_or_default(),
                                        image_paintable: Some(paintable),
                                        video: None,
                                        title: name,
                                        details: false,
                                    },
                                );
                            }
                            Some(paintable) => {
                                let view_for_open = view.downgrade();
                                crate::chat::present_image_viewer(
                                    &view,
                                    &paintable,
                                    &name,
                                    crate::chat::ViewerActions {
                                        save: None,
                                        open_external: Some(Box::new(move || {
                                            if let Some(view) = view_for_open.upgrade() {
                                                open_externally(&view, &item);
                                            }
                                        })),
                                    },
                                );
                            }
                            None => crate::support::widgets::toast_near(
                                &view,
                                &gettext("Breve couldn't open this image"),
                            ),
                        }
                    }
                    FileKind::Video | FileKind::Audio => {
                        match crate::chat::write_media_temp_async(name, bytes).await {
                            Some(path) => {
                                super::detail::play_in_preview(&view, &path, asked_in.as_ref());
                            }
                            None => crate::support::widgets::toast_near(
                                &view,
                                &gettext("Breve couldn't play this file"),
                            ),
                        }
                    }
                    FileKind::Document => hand_over(&view, name, bytes).await,
                }
            }
            .await;
            button.set_sensitive(true);
        }
    ));
}

pub(super) fn open_externally(view: &RoomFilesView, item: &FileObject) {
    let Some(room) = view.imp().room.borrow().clone() else {
        return;
    };
    let file = item.file();
    let again = glib::clone!(
        #[weak]
        view,
        #[weak]
        item,
        move || open_externally(&view, &item)
    );
    if crate::chat::refuses_file(view.upcast_ref(), &room, file, again) {
        return;
    }
    let (name, source) = (file.file_name.clone(), file.source.clone());
    glib::spawn_future_local(weak!(view, async move {
        match crate::chat::download_media_bytes(room, source).await {
            Ok(bytes) => hand_over(&view, name, bytes).await,
            Err(error) => {
                tracing::warn!(%error, "failed to download shared file to open");
                crate::support::widgets::toast_near(
                    &view,
                    &gettext("Breve couldn't download this file"),
                );
            }
        }
    }));
}

async fn hand_over(view: &RoomFilesView, name: String, bytes: Vec<u8>) {
    match crate::chat::write_media_temp_async(name, bytes).await {
        Some(path) => crate::chat::open_in_system_app(view, &path),
        None => {
            crate::support::widgets::toast_near(view, &gettext("Breve couldn't open this file"));
        }
    }
}

pub(super) fn save(view: &RoomFilesView, item: &FileObject) {
    let Some(room) = view.imp().room.borrow().clone() else {
        return;
    };
    let file = item.file();
    let again = glib::clone!(
        #[weak]
        view,
        #[weak]
        item,
        move || save(&view, &item)
    );
    if crate::chat::refuses_file(view.upcast_ref(), &room, file, again) {
        return;
    }
    let source = file.source.clone();

    let window = view.root().and_downcast::<gtk::Window>();
    crate::support::files::ask_save(
        window.as_ref(),
        &gettext("Save File"),
        &save_name(&file.file_name),
        weak!(view, move |chosen| write_to(
            &view,
            room.clone(),
            source,
            chosen
        )),
    );
}

fn write_to(
    view: &RoomFilesView,
    room: matrix_sdk::Room,
    source: matrix_sdk::ruma::events::room::MediaSource,
    chosen: crate::support::files::Chosen,
) {
    glib::spawn_future_local(weak!(view, async move {
        // Write through `Chosen`, as a picker can return a document with no file behind it (see
        // `crate::support::files`).
        let outcome = match crate::chat::download_media_bytes(room, source).await {
            Ok(bytes) => chosen.write(bytes).await,
            Err(error) => Err(error),
        };
        match outcome {
            Ok(()) => {
                crate::support::widgets::toast_near(&view, &gettext("File saved"));
            }
            Err(error) => {
                tracing::warn!(%error, "failed to save shared file");
                crate::support::widgets::toast_near(
                    &view,
                    &gettext("Breve couldn't save this file"),
                );
            }
        }
    }));
}

/// Keeps the last path component, to stay in the picked directory. Strips control and hidden format
/// (type disguise) characters and a leading dot.
pub(crate) fn save_name(file_name: &str) -> String {
    let visible = crate::support::chars::visible(file_name);
    std::path::Path::new(visible.trim())
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.trim().trim_start_matches('.'))
        .filter(|name| !name.is_empty())
        .map_or_else(|| gettext("file"), ToOwned::to_owned)
}

#[cfg(test)]
mod tests {
    use super::save_name;

    #[test]
    fn save_name_strips_directories() {
        assert_eq!(save_name("holiday.png"), "holiday.png");
        assert_eq!(save_name("../../etc/passwd"), "passwd");
        assert_eq!(save_name("/etc/shadow"), "shadow");
        assert_eq!(save_name("nested/dir/report.pdf"), "report.pdf");
        assert_eq!(save_name("   "), "file");
        assert_eq!(save_name(".."), "file");
        assert_eq!(save_name("/"), "file");
        assert_eq!(save_name(""), "file");
    }

    // A direction control makes a name read as another type, and a leading dot hides the file.
    #[test]
    fn save_name_strips_hiding_chars() {
        assert_eq!(save_name("invoice\u{202E}fdp.exe"), "invoicefdp.exe");
        assert_eq!(save_name("a\u{200B}b\u{2066}.png"), "ab.png");
        assert_eq!(save_name(".bashrc"), "bashrc");
        assert_eq!(save_name("...hidden.txt"), "hidden.txt");
        assert_eq!(save_name("\u{202E}"), "file");
        assert_eq!(save_name("tab\there.txt"), "tabhere.txt");
    }
}
