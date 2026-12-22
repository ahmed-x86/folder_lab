//! freedesktop.org Trash Specification implementation.
//! https://specifications.freedesktop.org/trash-spec/latest/
//!
//! Supports:
//! - Home trash (`$XDG_DATA_HOME/Trash`)
//! - Per-mount topdir trash (`$topdir/.Trash/$uid` with sticky-bit & non-symlink
//!   checks, and `$topdir/.Trash-$uid`)
//! - Safe fallback to home trash when a per-mount trash cannot be created
//! - Atomic `.trashinfo` creation with collision handling
//! - Listing, restoring (with destination collision handling), permanent delete,
//!   and emptying trash.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::fs_ops::{move_entry, read_mounts, remove_entry, unique_destination};
use crate::xdg;

#[derive(Debug, Clone)]
pub struct TrashItem {
    pub display_name: String,
    pub original_path: PathBuf,
    pub deletion_date: String,
    pub deletion_timestamp: i64,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub trashed_file_path: PathBuf,
    pub trashinfo_path: PathBuf,
}

#[derive(Debug, Clone)]
struct TrashLocation {
    trash_dir: PathBuf,
    /// Present for per-mount trash directories; relative `Path=` values inside
    /// `.trashinfo` are resolved against this directory.
    topdir: Option<PathBuf>,
}

fn current_uid() -> u32 {
    unsafe { libc::getuid() }
}

pub fn home_trash_dir() -> PathBuf {
    xdg::data_home().join("Trash")
}

fn ensure_dir_0700(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path)
        .map_err(|e| format!("could not create {}: {e}", path.display()))?;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    Ok(())
}

fn ensure_trash_layout(trash_dir: &Path) -> Result<(), String> {
    ensure_dir_0700(trash_dir)?;
    ensure_dir_0700(&trash_dir.join("files"))?;
    ensure_dir_0700(&trash_dir.join("info"))?;
    Ok(())
}

fn is_valid_shared_trash(dot_trash: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(dot_trash) else {
        return false;
    };
    // Spec: MUST exist, MUST be a directory (not a symlink), and MUST have sticky bit.
    !meta.file_type().is_symlink() && meta.is_dir() && (meta.mode() & 0o1000) != 0
}

/// Walks parent directories while `st_dev` matches to find the mount topdir.
pub fn mount_point_for(path: &Path) -> Option<PathBuf> {
    let meta = fs::symlink_metadata(path).ok()?;
    let dev = meta.dev();
    let mut current = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    while let Some(parent) = current.parent() {
        if parent == current {
            break;
        }
        if let Ok(pmeta) = fs::symlink_metadata(parent) {
            if pmeta.dev() != dev {
                return Some(current);
            }
            current = parent.to_path_buf();
        } else {
            return Some(current);
        }
    }
    Some(current)
}

fn select_trash_location(path: &Path, home_trash: &Path, uid: u32) -> Result<TrashLocation, String> {
    let item_meta = fs::symlink_metadata(path)
        .map_err(|e| format!("cannot inspect {}: {e}", path.display()))?;
    let item_dev = item_meta.dev();

    // Ensure home trash parent / dir exists so we can compare device ids.
    let home_dev = fs::symlink_metadata(home_trash)
        .or_else(|_| {
            home_trash
                .parent()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no parent"))
                .and_then(|p| {
                    let _ = fs::create_dir_all(p);
                    fs::symlink_metadata(p)
                })
        })
        .map(|m| m.dev())
        .ok();

    if home_dev == Some(item_dev) {
        ensure_trash_layout(home_trash)?;
        return Ok(TrashLocation {
            trash_dir: home_trash.to_path_buf(),
            topdir: None,
        });
    }

    // Per-mount trash (Method 1: $topdir/.Trash/$uid; Method 2: $topdir/.Trash-$uid)
    if let Some(topdir) = mount_point_for(path) {
        let dot_trash = topdir.join(".Trash");
        if is_valid_shared_trash(&dot_trash) {
            let candidate = dot_trash.join(uid.to_string());
            if ensure_trash_layout(&candidate).is_ok() {
                return Ok(TrashLocation {
                    trash_dir: candidate,
                    topdir: Some(topdir),
                });
            }
        }

        let user_dot_trash = topdir.join(format!(".Trash-{uid}"));
        if ensure_trash_layout(&user_dot_trash).is_ok() {
            return Ok(TrashLocation {
                trash_dir: user_dot_trash,
                topdir: Some(topdir),
            });
        }
    }

    // Safe fallback when per-mount trash is unavailable: use home trash.
    ensure_trash_layout(home_trash)?;
    Ok(TrashLocation {
        trash_dir: home_trash.to_path_buf(),
        topdir: None,
    })
}

fn split_trash_name(base: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (base, "");
    }
    match base.rfind('.') {
        Some(idx) if idx > 0 => (&base[..idx], &base[idx..]),
        _ => (base, ""),
    }
}

fn encode_trashinfo_path(path: &Path, topdir: Option<&Path>) -> String {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|c| c.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let rel_or_abs = if let Some(top) = topdir {
        if let Ok(rel) = abs.strip_prefix(top) {
            if !rel.as_os_str().is_empty() {
                rel.to_path_buf()
            } else {
                abs
            }
        } else {
            abs
        }
    } else {
        abs
    };
    xdg::percent_encode_path_bytes(rel_or_abs.as_os_str().as_bytes())
}

fn decode_trashinfo_path(raw: &str, base_dir: Option<&Path>) -> PathBuf {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let decoded = xdg::percent_decode_bytes(raw.trim());
    let path = PathBuf::from(OsString::from_vec(decoded));
    if path.is_absolute() {
        path
    } else if let Some(base) = base_dir {
        base.join(path)
    } else {
        xdg::home_dir().map(|h| h.join(&path)).unwrap_or(path)
    }
}

fn move_to_trash_in(path: &Path, home_trash: &Path, uid: u32) -> Result<PathBuf, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("cannot access {}: {e}", path.display()))?;
    let is_dir = meta.file_type().is_dir();

    let loc = select_trash_location(path, home_trash, uid)?;

    // Refuse trashing the trash directory itself.
    if let (Ok(p_canon), Ok(t_canon)) = (fs::canonicalize(path), fs::canonicalize(&loc.trash_dir)) {
        if p_canon == t_canon || t_canon.starts_with(&p_canon) {
            return Err("cannot move the Trash directory into Trash".to_string());
        }
    }

    let base_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("item");
    let (stem, ext) = split_trash_name(base_name, is_dir);

    let files_dir = loc.trash_dir.join("files");
    let info_dir = loc.trash_dir.join("info");

    let encoded_path = encode_trashinfo_path(path, loc.topdir.as_deref());
    let deletion_date = xdg::format_iso8601_local(xdg::now_unix_secs());
    let trashinfo_body = format!("[Trash Info]\nPath={encoded_path}\nDeletionDate={deletion_date}\n");

    let mut attempt = 1usize;
    let (chosen_name, info_path) = loop {
        let candidate = if attempt == 1 {
            base_name.to_string()
        } else {
            format!("{stem}.{attempt}{ext}")
        };
        let dest_file = files_dir.join(&candidate);
        let dest_info = info_dir.join(format!("{candidate}.trashinfo"));

        if fs::symlink_metadata(&dest_file).is_err() {
            match OpenOptions::new().write(true).create_new(true).open(&dest_info) {
                Ok(mut f) => {
                    if let Err(err) = f.write_all(trashinfo_body.as_bytes()) {
                        let _ = fs::remove_file(&dest_info);
                        return Err(format!("could not write {}: {err}", dest_info.display()));
                    }
                    break (candidate, dest_info);
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => {
                    return Err(format!("could not create {}: {err}", dest_info.display()));
                }
            }
        }
        attempt += 1;
        if attempt > 10_000 {
            return Err("could not allocate unique trash entry name".to_string());
        }
    };

    let dest_file = files_dir.join(&chosen_name);
    if let Err(err) = move_entry(path, &dest_file) {
        let _ = fs::remove_file(&info_path);
        return Err(format!("could not move {} to Trash: {err}", path.display()));
    }

    Ok(dest_file)
}

/// Moves `path` to the appropriate XDG Trash directory.
pub fn move_to_trash(path: &Path) -> Result<PathBuf, String> {
    move_to_trash_in(path, &home_trash_dir(), current_uid())
}

fn parse_trashinfo(
    info_path: &Path,
    files_dir: &Path,
    base_for_relative: Option<&Path>,
) -> Option<TrashItem> {
    let file_name = info_path.file_name()?.to_str()?;
    let trash_name = file_name.strip_suffix(".trashinfo")?.to_string();
    let trashed_file_path = files_dir.join(&trash_name);
    let meta = fs::symlink_metadata(&trashed_file_path).ok()?;

    let text = fs::read_to_string(info_path).ok()?;
    let mut in_header = false;
    let mut raw_path: Option<String> = None;
    let mut deletion_date = String::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_header = trimmed == "[Trash Info]";
            continue;
        }
        if !in_header || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            match k.trim() {
                "Path" => raw_path = Some(v.trim().to_string()),
                "DeletionDate" => deletion_date = v.trim().to_string(),
                _ => {}
            }
        }
    }

    let original_path = decode_trashinfo_path(&raw_path?, base_for_relative);
    let display_name = original_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| trash_name.clone());

    let deletion_timestamp = xdg::parse_iso8601_timestamp(&deletion_date).unwrap_or(0);
    let is_dir = meta.file_type().is_dir();
    let size_bytes = if is_dir { 0 } else { meta.len() };

    Some(TrashItem {
        display_name,
        original_path,
        deletion_date,
        deletion_timestamp,
        is_dir,
        size_bytes,
        trashed_file_path,
        trashinfo_path: info_path.to_path_buf(),
    })
}

fn discover_trash_locations(home_trash: &Path, uid: u32) -> Vec<TrashLocation> {
    let mut locations = Vec::new();
    let mut seen_dirs: HashSet<(u64, u64)> = HashSet::new();

    let mut push_if_valid = |trash_dir: PathBuf, topdir: Option<PathBuf>| {
        if let Ok(meta) = fs::metadata(&trash_dir) {
            let key = (meta.dev(), meta.ino());
            if seen_dirs.insert(key) && trash_dir.join("info").is_dir() && trash_dir.join("files").is_dir() {
                locations.push(TrashLocation { trash_dir, topdir });
            }
        }
    };

    push_if_valid(home_trash.to_path_buf(), None);

    for mount in read_mounts() {
        let topdir = PathBuf::from(&mount.mount);
        let shared = topdir.join(".Trash");
        if is_valid_shared_trash(&shared) {
            push_if_valid(shared.join(uid.to_string()), Some(topdir.clone()));
        }
        push_if_valid(topdir.join(format!(".Trash-{uid}")), Some(topdir));
    }

    locations
}

fn list_trash_in(home_trash: &Path, uid: u32) -> Vec<TrashItem> {
    let mut items = Vec::new();
    for loc in discover_trash_locations(home_trash, uid) {
        let info_dir = loc.trash_dir.join("info");
        let files_dir = loc.trash_dir.join("files");
        let Ok(entries) = fs::read_dir(&info_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("trashinfo") {
                if let Some(item) = parse_trashinfo(&path, &files_dir, loc.topdir.as_deref()) {
                    items.push(item);
                }
            }
        }
    }
    items.sort_by(|a, b| {
        b.deletion_timestamp
            .cmp(&a.deletion_timestamp)
            .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
    });
    items
}

/// Lists all items currently in the user's home and per-mount Trash directories.
pub fn list_trash() -> Vec<TrashItem> {
    list_trash_in(&home_trash_dir(), current_uid())
}

/// Restores a trashed item back to its original path, avoiding overwriting existing files.
pub fn restore_item(item: &TrashItem) -> Result<PathBuf, String> {
    let parent = item
        .original_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| "trashed item has no valid parent path".to_string())?;

    fs::create_dir_all(parent)
        .map_err(|e| format!("could not create {}: {e}", parent.display()))?;

    let file_name = item
        .original_path
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new(&item.display_name));
    let dest = unique_destination(parent, file_name, item.is_dir, false);

    move_entry(&item.trashed_file_path, &dest)
        .map_err(|e| format!("could not restore {}: {e}", item.display_name))?;
    let _ = fs::remove_file(&item.trashinfo_path);
    Ok(dest)
}

/// Permanently deletes a single item from Trash.
pub fn delete_permanently(item: &TrashItem) -> Result<(), String> {
    if fs::symlink_metadata(&item.trashed_file_path).is_ok() {
        remove_entry(&item.trashed_file_path)
            .map_err(|e| format!("could not delete {}: {e}", item.display_name))?;
    }
    if fs::symlink_metadata(&item.trashinfo_path).is_ok() {
        fs::remove_file(&item.trashinfo_path)
            .map_err(|e| format!("could not remove trashinfo: {e}"))?;
    }
    Ok(())
}

/// Empties all discovered Trash directories.
pub fn empty_trash() -> Result<(), String> {
    for item in list_trash() {
        delete_permanently(&item)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    fn temp_sandbox(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("folder_lab_trash_test_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn trash_round_trip_writes_spec_trashinfo_and_restores() {
        let root = temp_sandbox("roundtrip");
        let home_trash = root.join("Trash");
        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();

        let file = work.join("hello world.txt");
        fs::write(&file, b"important data").unwrap();

        move_to_trash_in(&file, &home_trash, current_uid()).unwrap();
        assert!(!file.exists());
        assert!(home_trash.join("files/hello world.txt").exists());

        let info_text = fs::read_to_string(home_trash.join("info/hello world.txt.trashinfo")).unwrap();
        assert!(info_text.starts_with("[Trash Info]\n"));
        assert!(info_text.contains("Path="));
        assert!(info_text.contains("hello%20world.txt"));
        assert!(info_text.contains("DeletionDate="));

        let items = list_trash_in(&home_trash, current_uid());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].original_path, file);

        let restored = restore_item(&items[0]).unwrap();
        assert_eq!(restored, file);
        assert_eq!(fs::read_to_string(&file).unwrap(), "important data");
        assert!(list_trash_in(&home_trash, current_uid()).is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trash_handles_name_collisions_on_delete_and_restore() {
        let root = temp_sandbox("collision");
        let home_trash = root.join("Trash");
        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();

        let file = work.join("dup.txt");
        fs::write(&file, b"first").unwrap();
        move_to_trash_in(&file, &home_trash, current_uid()).unwrap();

        fs::write(&file, b"second").unwrap();
        move_to_trash_in(&file, &home_trash, current_uid()).unwrap();

        let items = list_trash_in(&home_trash, current_uid());
        assert_eq!(items.len(), 2);

        // Recreate original file so restore hits a collision too.
        fs::write(&file, b"current").unwrap();
        let restored = restore_item(&items[0]).unwrap();
        assert_ne!(restored, file);
        assert!(restored.exists());
        assert_eq!(fs::read_to_string(&file).unwrap(), "current");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trash_delete_permanently_removes_files_and_info() {
        let root = temp_sandbox("perm_delete");
        let home_trash = root.join("Trash");
        let work = root.join("work");
        fs::create_dir_all(work.join("folder")).unwrap();
        File::create(work.join("folder/inner.txt")).unwrap();

        move_to_trash_in(&work.join("folder"), &home_trash, current_uid()).unwrap();
        let items = list_trash_in(&home_trash, current_uid());
        assert_eq!(items.len(), 1);
        assert!(items[0].is_dir);

        delete_permanently(&items[0]).unwrap();
        assert!(list_trash_in(&home_trash, current_uid()).is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
