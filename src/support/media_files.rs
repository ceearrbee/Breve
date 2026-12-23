/// Mode 0600 keeps other local users from reading decrypted content.
pub(crate) fn write_media_temp(name: &str, bytes: &[u8]) -> Option<std::path::PathBuf> {
    write_media_file(name, bytes, "")
}

/// The owner deletes this copy, so two owners of the same bytes must never share a file.
pub(crate) fn write_media_copy(name: &str, bytes: &[u8]) -> Option<std::path::PathBuf> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let copy = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    write_media_file(name, bytes, &format!("-{}-{copy}", std::process::id()))
}

/// The file name is sender-chosen, and a `#` or `?` in the extension would cut a URI's path short.
pub(crate) fn safe_extension(name: &str) -> &str {
    std::path::Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .filter(|ext| {
            (1..=16).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric())
        })
        .unwrap_or("bin")
}

fn write_media_file(name: &str, bytes: &[u8], suffix: &str) -> Option<std::path::PathBuf> {
    let extension = safe_extension(name);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash_slice(bytes, &mut hasher);
    let stamp = std::hash::Hasher::finish(&hasher);
    let path = crate::support::paths::private_cache_dir("media")?
        .join(format!("{stamp:016x}{suffix}.{extension}"));
    crate::support::paths::write_private(&path, bytes)
        .map_err(|error| tracing::warn!(%error, "failed to write media temp file"))
        .ok()?;
    // Sweeps after the write, so the new file is fresh and the sweep can't take it.
    crate::support::paths::sweep_old_media();
    Some(path)
}

pub(crate) async fn write_media_temp_async(
    name: String,
    bytes: Vec<u8>,
) -> Option<std::path::PathBuf> {
    crate::support::runtime::spawn_blocking_tokio(move || write_media_temp(&name, &bytes))
        .await
        .unwrap_or_default()
}

pub(crate) async fn write_media_copy_async(
    name: String,
    bytes: Vec<u8>,
) -> Option<std::path::PathBuf> {
    crate::support::runtime::spawn_blocking_tokio(move || write_media_copy(&name, &bytes))
        .await
        .unwrap_or_default()
}
