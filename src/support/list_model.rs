use gtk::prelude::*;

/// `ListModelExtManual::iter` would assert the model's item type, and a filter model reports
/// `GObject`.
pub(crate) fn items<T: IsA<glib::Object>>(
    model: &impl IsA<gtk::gio::ListModel>,
) -> impl Iterator<Item = T> {
    let model = model.as_ref().clone();
    (0..model.n_items()).filter_map(move |at| model.item(at).and_downcast::<T>())
}
