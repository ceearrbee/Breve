use adw::prelude::*;
use gettextrs::gettext;

use super::text;
use crate::matrix::{
    ExportCap, ExportFormat, ExportInclude, ExportMedia, ExportOptions, ExportPackaging,
};

pub(super) fn offered_formats() -> [(ExportFormat, String, String); 4] {
    [
        (
            ExportFormat::Html,
            gettext("Web page"),
            gettext("HTML, for reading in a browser"),
        ),
        (
            ExportFormat::Markdown,
            gettext("Markdown"),
            gettext("Text with formatting"),
        ),
        (
            ExportFormat::Text,
            gettext("Plain text"),
            gettext("One line per message"),
        ),
        (
            ExportFormat::Json,
            gettext("JSON"),
            gettext("Data for other programs"),
        ),
    ]
}

const INCLUDES: [ExportInclude; 3] = [
    ExportInclude::All,
    ExportInclude::Pictures,
    ExportInclude::None,
];
const CAPS: [ExportCap; 3] = [ExportCap::Mb25, ExportCap::Mb100, ExportCap::None];
const PACKAGINGS: [ExportPackaging; 3] = [
    ExportPackaging::PageAndFolder,
    ExportPackaging::OnePage,
    ExportPackaging::Zip,
];

#[derive(Debug, Clone)]
pub(super) struct Form {
    pub(super) page: adw::PreferencesPage,
    formats: Vec<(ExportFormat, gtk::CheckButton)>,
    files: adw::PreferencesGroup,
    include: adw::ComboRow,
    cap: adw::ComboRow,
    packaging: adw::ComboRow,
}

impl Form {
    pub(super) fn new(options: ExportOptions) -> Self {
        let page = adw::PreferencesPage::new();
        let format_group = adw::PreferencesGroup::builder()
            .title(gettext("Format"))
            .build();
        let mut formats = Vec::new();
        let mut first: Option<gtk::CheckButton> = None;
        for (format, title, subtitle) in offered_formats() {
            let check = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .active(format == options.format)
                .build();
            check.set_group(first.as_ref());
            first.get_or_insert_with(|| check.clone());
            let row = adw::ActionRow::builder()
                .title(title)
                .subtitle(subtitle)
                .activatable_widget(&check)
                .build();
            row.add_prefix(&check);
            format_group.add(&row);
            formats.push((format, check));
        }
        page.add(&format_group);

        let files = adw::PreferencesGroup::builder()
            .title(gettext("Pictures and files"))
            .description(gettext(
                "Only a web page can include files. Each file is downloaded and decrypted on this device.",
            ))
            .build();
        let include = combo(
            &gettext("Include"),
            None,
            &[
                gettext("All files"),
                gettext("Pictures only"),
                gettext("None, a link to each"),
            ],
            index_of(&INCLUDES, options.media.include),
        );
        let cap = combo(
            &gettext("Largest file"),
            Some(&gettext("Larger files stay links")),
            &CAPS.map(text::cap_label),
            index_of(&CAPS, options.media.cap),
        );
        let packaging = combo(
            &gettext("Save as"),
            Some(&text::packaging_subtitle(options.media.packaging)),
            &[
                gettext("Page and folder"),
                gettext("One page"),
                gettext("ZIP file"),
            ],
            index_of(&PACKAGINGS, options.media.packaging),
        );
        files.add(&include);
        files.add(&cap);
        files.add(&packaging);
        page.add(&files);

        let note = adw::PreferencesGroup::builder()
            .description(gettext(
                "Reads the room's full history first. Exporting a large room can take several minutes.",
            ))
            .build();
        page.add(&note);

        let form = Self {
            page,
            formats,
            files,
            include,
            cap,
            packaging,
        };
        form.connect_signals();
        form.sync();
        form
    }

    pub(super) fn options(&self) -> ExportOptions {
        let format = self
            .formats
            .iter()
            .find(|(_, check)| check.is_active())
            .map_or(ExportFormat::Html, |(format, _)| *format);
        ExportOptions {
            format,
            media: ExportMedia {
                include: pick(&INCLUDES, &self.include),
                cap: pick(&CAPS, &self.cap),
                packaging: pick(&PACKAGINGS, &self.packaging),
            },
        }
    }

    // Handlers hold the form weakly and it doesn't keep itself alive.
    fn connect_signals(&self) {
        for (_, check) in &self.formats {
            let form = self.downgrade();
            check.connect_toggled(move |_| form.sync());
        }
        for row in [&self.include, &self.packaging] {
            let form = self.downgrade();
            row.connect_selected_notify(move |_| form.sync());
        }
    }

    fn downgrade(&self) -> WeakForm {
        WeakForm {
            page: self.page.downgrade(),
            formats: self
                .formats
                .iter()
                .map(|(format, check)| (*format, check.downgrade()))
                .collect(),
            files: self.files.downgrade(),
            include: self.include.downgrade(),
            cap: self.cap.downgrade(),
            packaging: self.packaging.downgrade(),
        }
    }

    fn sync(&self) {
        let options = self.options();
        self.files.set_sensitive(options.offers_files());
        let with_files = options.media.include != ExportInclude::None;
        self.cap.set_sensitive(with_files);
        self.packaging.set_sensitive(with_files);
        self.packaging
            .set_subtitle(&text::packaging_subtitle(options.media.packaging));
    }
}

#[derive(Debug)]
struct WeakForm {
    page: glib::WeakRef<adw::PreferencesPage>,
    formats: Vec<(ExportFormat, glib::WeakRef<gtk::CheckButton>)>,
    files: glib::WeakRef<adw::PreferencesGroup>,
    include: glib::WeakRef<adw::ComboRow>,
    cap: glib::WeakRef<adw::ComboRow>,
    packaging: glib::WeakRef<adw::ComboRow>,
}

impl WeakForm {
    fn sync(&self) {
        if let Some(form) = self.upgrade() {
            form.sync();
        }
    }

    fn upgrade(&self) -> Option<Form> {
        let formats = self
            .formats
            .iter()
            .map(|(format, check)| check.upgrade().map(|check| (*format, check)))
            .collect::<Option<Vec<_>>>()?;
        Some(Form {
            page: self.page.upgrade()?,
            formats,
            files: self.files.upgrade()?,
            include: self.include.upgrade()?,
            cap: self.cap.upgrade()?,
            packaging: self.packaging.upgrade()?,
        })
    }
}

fn combo(title: &str, subtitle: Option<&str>, choices: &[String], selected: u32) -> adw::ComboRow {
    let names: Vec<&str> = choices.iter().map(String::as_str).collect();
    let row = adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(&names))
        .selected(selected)
        .build();
    if let Some(subtitle) = subtitle {
        row.set_subtitle(subtitle);
    }
    row
}

fn index_of<T: Copy + PartialEq>(choices: &[T], value: T) -> u32 {
    choices
        .iter()
        .position(|choice| *choice == value)
        .and_then(|at| u32::try_from(at).ok())
        .unwrap_or(0)
}

fn pick<T: Copy>(choices: &[T; 3], row: &adw::ComboRow) -> T {
    usize::try_from(row.selected())
        .ok()
        .and_then(|at| choices.get(at).copied())
        .unwrap_or(choices[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_offered_once_described() {
        let offered = offered_formats();
        for format in [
            ExportFormat::Text,
            ExportFormat::Markdown,
            ExportFormat::Html,
            ExportFormat::Json,
        ] {
            assert_eq!(
                offered.iter().filter(|(f, ..)| *f == format).count(),
                1,
                "{format:?} is listed once"
            );
        }
        for (_, title, subtitle) in &offered {
            assert!(!title.trim().is_empty());
            assert!(!subtitle.trim().is_empty());
        }
        // HTML comes first as the only format that can include files.
        assert_eq!(offered[0].0, ExportFormat::Html);
    }

    #[test]
    fn each_choice_has_index() {
        assert_eq!(index_of(&INCLUDES, ExportInclude::None), 2);
        assert_eq!(index_of(&CAPS, ExportCap::Mb100), 1);
        assert_eq!(index_of(&PACKAGINGS, ExportPackaging::Zip), 2);
    }
}
