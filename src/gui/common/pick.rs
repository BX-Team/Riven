use std::path::PathBuf;

use rust_i18n::t;

pub const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
/// Mods, resource packs and shader packs alike.
pub const CONTENT: &[&str] = &["jar", "zip"];
pub const PACKS: &[&str] = &["riven", "mrpack", "zip"];
pub const MRPACKS: &[&str] = &["mrpack", "zip"];

/// The system file picker showing `extensions` first, or any file when there are none; empty when cancelled.
pub async fn files(name: impl Into<String>, extensions: &[&str], multiple: bool) -> Vec<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new();
    if !extensions.is_empty() {
        dialog = dialog.add_filter(name, extensions);
        // macOS merges every filter into one list, so a catch-all would undo the first.
        if !cfg!(target_os = "macos") {
            dialog = dialog.add_filter(t!("pick.all_files"), &["*"]);
        }
    }
    if multiple {
        dialog
            .pick_files()
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|f| f.path().to_owned())
            .collect()
    } else {
        dialog
            .pick_file()
            .await
            .map(|f| f.path().to_owned())
            .into_iter()
            .collect()
    }
}

/// The system save dialog for a file of `extension`, suggesting `file_name`; none when cancelled.
pub async fn save(name: impl Into<String>, extension: &str, file_name: &str) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .add_filter(name, &[extension])
        .set_file_name(file_name)
        .save_file()
        .await
        .map(|f| f.path().to_owned())
}
