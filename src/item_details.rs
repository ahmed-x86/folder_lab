//! Item details shared by the details pane and the properties dialog:
//! size / item-count walks (for files and folders) plus the background
//! plumbing that fills the UI once a walk finishes.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::SystemTime;

use slint::ComponentHandle;

use crate::fs_ops::{
    disk_space, format_count, format_size, format_system_time, read_mounts,
};
use crate::AppWindow;

/// Totals collected while walking a file or a folder tree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DirStats {
    /// Sum of the entries' apparent sizes (`st_size`).
    pub total_bytes: u64,
    /// Sum of the blocks actually allocated on disk (`st_blocks * 512`).
    pub on_disk_bytes: u64,
    pub dir_count: u64,
    pub file_count: u64,
    pub hidden_count: u64,
}

/// Walks `path` (a file or a folder) and collects sizes and counts.
///
/// Returns `None` when the path cannot be read or when `should_stop` asks to
/// cancel (used when the selection or dialog changed while walking).
pub fn compute_item_stats(path: &Path, should_stop: impl Fn() -> bool) -> Option<DirStats> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_dir() {
        return Some(DirStats {
            total_bytes: meta.len(),
            on_disk_bytes: meta.blocks() * 512,
            dir_count: 0,
            file_count: 1,
            hidden_count: 0,
        });
    }

    let mut stats = DirStats {
        // Include the folder itself, like `du` does.
        on_disk_bytes: meta.blocks() * 512,
        ..DirStats::default()
    };
    let mut stack = vec![path.to_path_buf()];

    while let Some(current_dir) = stack.pop() {
        if should_stop() {
            return None;
        }

        let Ok(entries) = fs::read_dir(&current_dir) else {
            continue;
        };

        for entry in entries.flatten() {
            if should_stop() {
                return None;
            }

            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if entry.file_name().to_string_lossy().starts_with('.') {
                stats.hidden_count += 1;
            }

            // Avoid following directory symlinks to prevent infinite loops
            if file_type.is_symlink() {
                stats.file_count += 1;
                if let Ok(meta) = entry.metadata() {
                    stats.total_bytes += meta.len();
                    stats.on_disk_bytes += meta.blocks() * 512;
                }
                continue;
            }

            if file_type.is_dir() {
                stats.dir_count += 1;
                if let Ok(meta) = entry.metadata() {
                    stats.on_disk_bytes += meta.blocks() * 512;
                }
                stack.push(entry.path());
            } else {
                stats.file_count += 1;
                if let Ok(meta) = entry.metadata() {
                    stats.total_bytes += meta.len();
                    stats.on_disk_bytes += meta.blocks() * 512;
                }
            }
        }
    }

    Some(stats)
}

/// "2.1 GB (2,290,288,392 bytes)" for a size row.
pub fn describe_size(bytes: u64) -> String {
    format!("{} ({} bytes)", format_size(bytes), format_count(bytes))
}

/// Allocated size on disk for a single path (file or folder entry).
pub fn on_disk_size(path: &Path) -> u64 {
    fs::symlink_metadata(path)
        .map(|meta| meta.blocks() * 512)
        .unwrap_or(0)
}

/// "79 files, 0 folders" (plus hidden items when there are any).
pub fn describe_items(stats: &DirStats) -> String {
    let files = if stats.file_count == 1 {
        "1 file".to_string()
    } else {
        format!("{} files", format_count(stats.file_count))
    };
    let folders = if stats.dir_count == 1 {
        "1 folder".to_string()
    } else {
        format!("{} folders", format_count(stats.dir_count))
    };
    let mut text = format!("{files}, {folders}");
    if stats.hidden_count > 0 {
        text.push_str(&format!(" ({} hidden)", format_count(stats.hidden_count)));
    }
    text
}

/// Filesystem that holds a path, resolved from `/proc/self/mounts`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilesystemInfo {
    pub fs_type: String,
    pub mount_point: String,
    pub device: String,
    pub total: u64,
    pub free: u64,
}

pub fn filesystem_info(path: &Path) -> FilesystemInfo {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mounts = read_mounts();
    let best = mounts
        .iter()
        .filter(|m| canonical.starts_with(&m.mount))
        .max_by_key(|m| m.mount.len());

    let Some(mount) = best else {
        return FilesystemInfo::default();
    };
    let (total, free) = disk_space(&mount.mount).unwrap_or((0, 0));
    FilesystemInfo {
        fs_type: mount.fstype.clone(),
        mount_point: mount.mount.clone(),
        device: mount.device.clone(),
        total,
        free,
    }
}

/// Formats a timestamp for the properties rows, "-" when unavailable.
pub fn format_time(time: Option<SystemTime>) -> String {
    time.map(format_system_time)
        .map(|(text, _)| text)
        .unwrap_or_else(|| "-".to_string())
}

/// Starts a background walk that fills the size and item counts of the
/// selected folder in the details pane.
///
/// `generation` is bumped by the caller whenever the selection changes, so a
/// walk that is no longer relevant stops early and never touches the UI.
pub fn update_details(
    ui: &AppWindow,
    generation: &Arc<AtomicU64>,
    path: PathBuf,
    selected_index: i32,
) {
    let gen = generation.load(Ordering::SeqCst);
    let gen_clone = generation.clone();
    let ui_weak = ui.as_weak();

    std::thread::spawn(move || {
        let stats = compute_item_stats(&path, || gen_clone.load(Ordering::SeqCst) != gen);

        if gen_clone.load(Ordering::SeqCst) != gen {
            return;
        }

        let _ = ui_weak.upgrade_in_event_loop(move |ui| {
            if ui.get_selected_index() != selected_index {
                return;
            }
            let mut cur_details = ui.get_selected_details();
            if cur_details.has_selection && cur_details.is_dir {
                if let Some(stats) = stats {
                    cur_details.size = format_size(stats.total_bytes).into();
                    cur_details.folders_count = format_count(stats.dir_count).into();
                    cur_details.files_count = format_count(stats.file_count).into();
                } else {
                    cur_details.size = "-".into();
                    cur_details.folders_count = "-".into();
                    cur_details.files_count = "-".into();
                }
                ui.set_selected_details(cur_details);
            }
        });
    });
}

/// Starts a background walk that fills the size rows of the properties
/// dialog.
///
/// `generation` is bumped by the caller every time the dialog is opened, so
/// only the newest walk is kept. Its result is dropped if the dialog was
/// closed or now shows another item.
pub fn update_properties(ui: &AppWindow, generation: &Arc<AtomicU64>, path: PathBuf) {
    let gen = generation.load(Ordering::SeqCst);
    let gen_clone = generation.clone();
    let ui_weak = ui.as_weak();
    let path_str = path.to_string_lossy().into_owned();

    std::thread::spawn(move || {
        let stats = compute_item_stats(&path, || gen_clone.load(Ordering::SeqCst) != gen);

        if gen_clone.load(Ordering::SeqCst) != gen {
            return;
        }

        let _ = ui_weak.upgrade_in_event_loop(move |ui| {
            if !ui.get_properties_visible() || ui.get_properties_data().path.as_str() != path_str {
                return;
            }
            let mut props = ui.get_properties_data();
            match stats {
                Some(stats) => {
                    props.size = describe_size(stats.total_bytes).into();
                    props.size_on_disk = describe_size(stats.on_disk_bytes).into();
                    props.items = describe_items(&stats).into();
                }
                None => {
                    props.size = "-".into();
                    props.size_on_disk = "-".into();
                    props.items = "-".into();
                }
            }
            ui.set_properties_data(props);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    #[test]
    fn compute_stats_walks_folders_and_counts_hidden_entries() {
        let temp_dir = std::env::temp_dir().join("folder_lab_test_item_stats");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();

        // Initially empty
        let stats = compute_item_stats(&temp_dir, || false).unwrap();
        assert_eq!(stats.dir_count, 0);
        assert_eq!(stats.file_count, 0);
        assert_eq!(stats.total_bytes, 0);

        // Add 2 files in root (one hidden)
        let mut f1 = File::create(temp_dir.join("f1.txt")).unwrap();
        f1.write_all(b"hello").unwrap();
        let mut f2 = File::create(temp_dir.join(".hidden")).unwrap();
        f2.write_all(b"world!").unwrap();

        // Add 1 subdirectory with 1 file inside
        let sub = temp_dir.join("subdir");
        fs::create_dir(&sub).unwrap();
        let mut f3 = File::create(sub.join("f3.txt")).unwrap();
        f3.write_all(b"1234").unwrap();

        let stats = compute_item_stats(&temp_dir, || false).unwrap();
        assert_eq!(stats.dir_count, 1);
        assert_eq!(stats.file_count, 3);
        assert_eq!(stats.hidden_count, 1);
        assert_eq!(stats.total_bytes, 5 + 6 + 4);
        assert!(stats.on_disk_bytes >= stats.total_bytes);

        // A plain file is reported directly.
        let file_stats = compute_item_stats(&temp_dir.join("f1.txt"), || false).unwrap();
        assert_eq!(file_stats.file_count, 1);
        assert_eq!(file_stats.total_bytes, 5);

        // Test cancellation
        let cancelled = compute_item_stats(&temp_dir, || true);
        assert!(cancelled.is_none());

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn describe_items_uses_singular_and_plural_forms() {
        let stats = DirStats {
            file_count: 1,
            dir_count: 2,
            ..DirStats::default()
        };
        assert_eq!(describe_items(&stats), "1 file, 2 folders");
    }

    #[test]
    fn filesystem_info_resolves_a_mount_for_the_repo() {
        let info = filesystem_info(Path::new(env!("CARGO_MANIFEST_DIR")));
        // On any normal Linux setup the checkout sits on a mount we can see.
        assert!(!info.mount_point.is_empty());
    }
}
