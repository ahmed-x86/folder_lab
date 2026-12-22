use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::icon_theme::IconTheme;
use crate::{BrowseState, DiskInfo, FileDetails, FileEntry, SortField, SortOrder};

/// Filesystems that represent a real, user-visible partition.
const REAL_FILESYSTEMS: &[&str] = &[
    "ext2", "ext3", "ext4", "btrfs", "xfs", "vfat", "exfat", "ntfs", "ntfs3", "f2fs", "jfs",
    "reiserfs", "bcachefs", "zfs", "fuseblk",
];

#[derive(Debug, Clone)]
pub struct MountEntry {
    pub device: String,
    pub mount: String,
    pub fstype: String,
}

pub fn decode_mount_field(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let octal = &value[i + 1..i + 4];
            if let Ok(byte) = u8::from_str_radix(octal, 8) {
                out.push(byte as char);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

pub fn decode_label(value: &str) -> String {
    value
        .replace("\\x20", " ")
        .replace("\\x09", "\t")
        .replace("\\x0a", "\n")
        .replace("\\x5c", "\\")
}

pub fn read_mounts() -> Vec<MountEntry> {
    let Ok(contents) = fs::read_to_string("/proc/self/mounts") else {
        return Vec::new();
    };

    contents
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let device = decode_mount_field(fields.next()?);
            let mount = decode_mount_field(fields.next()?);
            let fstype = fields.next()?.to_string();

            if !device.starts_with("/dev/") {
                return None;
            }
            if device.starts_with("/dev/loop") || device.starts_with("/dev/zram") {
                return None;
            }
            if !REAL_FILESYSTEMS.contains(&fstype.as_str()) {
                return None;
            }

            Some(MountEntry {
                device,
                mount,
                fstype,
            })
        })
        .collect()
}

pub fn one_per_device(entries: Vec<MountEntry>) -> Vec<MountEntry> {
    let mut by_device: HashMap<String, Vec<MountEntry>> = HashMap::new();
    for entry in entries {
        by_device.entry(entry.device.clone()).or_default().push(entry);
    }

    let mut result: Vec<MountEntry> = by_device
        .into_values()
        .filter_map(|mounts| mounts.into_iter().min_by_key(|m| mount_rank(&m.mount)))
        .collect();

    result.sort_by(|a, b| {
        mount_rank(&a.mount)
            .cmp(&mount_rank(&b.mount))
            .then_with(|| a.device.cmp(&b.device))
    });
    result
}

fn mount_rank(mount: &str) -> (u8, usize, usize) {
    match mount {
        "/" => (0, 0, 0),
        "/boot" => (1, 0, 0),
        _ => (2, mount.matches('/').count(), mount.len()),
    }
}

pub fn filesystem_labels() -> HashMap<String, String> {
    let mut labels = HashMap::new();

    for directory in ["/dev/disk/by-label", "/dev/disk/by-partlabel"] {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };

        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(decode_label) else {
                continue;
            };
            let Ok(target) = fs::canonicalize(entry.path()) else {
                continue;
            };
            labels
                .entry(target.to_string_lossy().into_owned())
                .or_insert(name);
        }
    }

    labels
}

pub fn disk_space(mount: &str) -> Option<(u64, u64)> {
    let path = CString::new(mount).ok()?;
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };

    if unsafe { libc::statvfs(path.as_ptr(), &mut stats) } != 0 {
        return None;
    }

    let block_size = stats.f_frsize as u64;
    let total = stats.f_blocks as u64 * block_size;
    let free = stats.f_bavail as u64 * block_size;
    Some((total, free))
}

pub fn pretty_mount_name(mount: &str) -> String {
    match mount {
        "/" => "OS".to_string(),
        "/boot" => "Boot".to_string(),
        "/home" => "Home".to_string(),
        "/var" => "Var".to_string(),
        _ => {
            let last = mount
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or("Disk");
            let mut chars = last.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "Disk".to_string(),
            }
        }
    }
}

pub fn format_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const TIB: f64 = 1024.0 * 1024.0 * 1024.0 * 1024.0;

    let tib = bytes as f64 / TIB;
    if tib >= 1.0 {
        let value = format!("{tib:.1}");
        format!("{} TB", value.trim_end_matches(".0"))
    } else {
        let gib = bytes as f64 / GIB;
        if gib >= 1.0 {
            let value = format!("{gib:.1}");
            format!("{} GB", value.trim_end_matches(".0"))
        } else {
            let mib = bytes as f64 / MIB;
            if mib >= 1.0 {
                format!("{:.1} MB", mib)
            } else {
                let kib = bytes as f64 / KIB;
                if kib >= 1.0 {
                    format!("{:.0} KB", kib)
                } else {
                    format!("{} B", bytes)
                }
            }
        }
    }
}

pub fn format_count(count: u64) -> String {
    let s = count.to_string();
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DirStats {
    pub total_bytes: u64,
    pub dir_count: u64,
    pub file_count: u64,
}

pub fn compute_dir_stats(path: &Path, should_stop: impl Fn() -> bool) -> Option<DirStats> {
    if fs::read_dir(path).is_err() {
        return None;
    }

    let mut total_bytes = 0u64;
    let mut dir_count = 0u64;
    let mut file_count = 0u64;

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

            // Avoid following directory symlinks to prevent infinite loops
            if file_type.is_symlink() {
                file_count += 1;
                if let Ok(meta) = entry.metadata() {
                    total_bytes += meta.len();
                }
                continue;
            }

            if file_type.is_dir() {
                dir_count += 1;
                stack.push(entry.path());
            } else {
                file_count += 1;
                if let Ok(meta) = entry.metadata() {
                    total_bytes += meta.len();
                }
            }
        }
    }

    Some(DirStats {
        total_bytes,
        dir_count,
        file_count,
    })
}

pub fn short_device(device: &str) -> &str {
    device.rsplit('/').next().unwrap_or(device)
}

pub fn collect_disks(icon_theme: &IconTheme) -> Vec<DiskInfo> {
    let labels = filesystem_labels();
    let disk_icon = icon_theme.icon_for_disk();

    one_per_device(read_mounts())
        .into_iter()
        .filter_map(|entry| {
            let (total, free) = disk_space(&entry.mount)?;
            if total == 0 {
                return None;
            }

            let used = ((total.saturating_sub(free)) as f64 / total as f64 * 100.0)
                .clamp(0.0, 100.0) as f32;

            let label = labels.get(&entry.device).cloned().or_else(|| {
                fs::canonicalize(Path::new(&entry.device))
                    .ok()
                    .and_then(|path| labels.get(&path.to_string_lossy().into_owned()).cloned())
            });

            let name = label.unwrap_or_else(|| pretty_mount_name(&entry.mount));
            let title = format!("{} ({})", name, short_device(&entry.device));

            Some(DiskInfo {
                title: title.into(),
                device: entry.device.into(),
                mount: entry.mount.into(),
                fs: entry.fstype.into(),
                total: format_size(total).into(),
                free: format!("{} free of {}", format_size(free), format_size(total)).into(),
                used,
                icon: disk_icon.clone(),
            })
        })
        .collect()
}

pub fn format_system_time(time: std::time::SystemTime) -> (String, i64) {
    let Ok(duration) = time.duration_since(UNIX_EPOCH) else {
        return ("-".to_string(), 0);
    };
    let secs = duration.as_secs() as i64;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::localtime_r(&secs, &mut tm);
    }
    let mut buf = [0u8; 64];
    let len = unsafe {
        libc::strftime(
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            b"%d/%m/%Y %H:%M\0".as_ptr() as *const libc::c_char,
            &tm,
        )
    };
    if len > 0 {
        let s = String::from_utf8_lossy(&buf[..len]).into_owned();
        (s, secs)
    } else {
        ("-".to_string(), secs)
    }
}

pub fn detect_file_type(path: &Path, is_dir: bool) -> &'static str {
    if is_dir {
        return "File folder";
    }
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return "File";
    };
    match ext.to_lowercase().as_str() {
        "txt" => "Text Document",
        "pdf" => "PDF Document",
        "doc" | "docx" => "Microsoft Word Document",
        "xls" | "xlsx" => "Microsoft Excel Spreadsheet",
        "ppt" | "pptx" => "Microsoft PowerPoint Presentation",
        "png" => "PNG Image",
        "jpg" | "jpeg" => "JPEG Image",
        "gif" => "GIF Image",
        "svg" => "SVG Document",
        "webp" => "WEBP Image",
        "mp3" | "wav" | "flac" | "aac" | "ogg" => "Audio File",
        "mp4" | "mkv" | "avi" | "webm" | "mov" => "Video File",
        "zip" | "tar" | "gz" | "xz" | "7z" | "bz2" => "Archive File",
        "rs" => "Rust Source File",
        "py" => "Python Source File",
        "js" | "mjs" | "cjs" => "JavaScript File",
        "ts" => "TypeScript File",
        "json" => "JSON File",
        "toml" => "TOML File",
        "yaml" | "yml" => "YAML File",
        "sh" | "bash" | "zsh" => "Shell Script",
        "html" | "htm" => "HTML Document",
        "css" => "Cascading Style Sheet",
        "exe" | "bin" => "Application",
        "iso" | "img" => "Disk Image",
        "slint" => "Slint Design File",
        _ => "File",
    }
}

pub fn read_directory(
    path: &Path,
    show_hidden: bool,
    sort_field: SortField,
    sort_order: SortOrder,
    icon_theme: &IconTheme,
) -> (BrowseState, Vec<FileEntry>) {
    let read_result = fs::read_dir(path);

    match read_result {
        Err(_) => (BrowseState::NoPermission, vec![]),
        Ok(iter) => {
            let mut entries: Vec<FileEntry> = iter
                .filter_map(|e| e.ok())
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let is_hidden = name.starts_with('.');
                    if is_hidden && !show_hidden {
                        return None;
                    }
                    let meta = e.metadata().ok()?;
                    let is_dir = meta.is_dir();
                    let len = meta.len();
                    let size_str = if is_dir {
                        String::new()
                    } else {
                        format_size(len)
                    };
                    let (date_str, date_secs) = meta
                        .modified()
                        .ok()
                        .map(format_system_time)
                        .unwrap_or_else(|| ("-".to_string(), 0));

                    let file_type = detect_file_type(&e.path(), is_dir);
                    let icon = icon_theme.icon_for_file(&e.path(), is_dir);

                    Some(FileEntry {
                        name: name.into(),
                        path: e.path().to_string_lossy().into_owned().into(),
                        is_dir,
                        size: size_str.into(),
                        size_bytes: len as i32,
                        date_modified: date_str.into(),
                        date_timestamp: date_secs as i32,
                        file_type: file_type.into(),
                        is_hidden,
                        is_cut: false,
                        is_copied: false,
                        selected: false,
                        icon,
                    })
                })
                .collect();

            if entries.is_empty() {
                (BrowseState::Empty, vec![])
            } else {
                sort_entries(&mut entries, sort_field, sort_order);
                (BrowseState::Directory, entries)
            }
        }
    }
}

pub fn sort_entries(entries: &mut [FileEntry], field: SortField, order: SortOrder) {
    entries.sort_by(|a, b| {
        // Folders always come first in file managers
        let dir_cmp = b.is_dir.cmp(&a.is_dir);
        if dir_cmp != std::cmp::Ordering::Equal {
            return dir_cmp;
        }

        let ordering = match field {
            SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortField::Date => a.date_timestamp.cmp(&b.date_timestamp),
            SortField::Type => a.file_type.to_lowercase().cmp(&b.file_type.to_lowercase())
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SortField::Size => a.size_bytes.cmp(&b.size_bytes)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        };

        match order {
            SortOrder::Ascending => ordering,
            SortOrder::Descending => ordering.reverse(),
        }
    });
}

pub fn get_file_details(item_path: &Path, icon_theme: &IconTheme) -> FileDetails {
    let Ok(meta) = fs::metadata(item_path) else {
        return FileDetails {
            name: item_path.file_name().unwrap_or_default().to_string_lossy().as_ref().into(),
            is_dir: false,
            is_disk: false,
            file_type: "Unknown".into(),
            location: item_path.parent().unwrap_or(item_path).to_string_lossy().as_ref().into(),
            date_modified: "-".into(),
            size: "-".into(),
            folders_count: "".into(),
            files_count: "".into(),
            free_space: "".into(),
            total_space: "".into(),
            used_space: "".into(),
            fs_type: "".into(),
            device: "".into(),
            disk_used_percent: 0.0,
            has_selection: true,
            icon: icon_theme.icon_for_file(item_path, false),
        };
    };

    let is_dir = meta.is_dir();
    let name = item_path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let location = item_path.parent().unwrap_or(item_path).to_string_lossy().into_owned();
    let (date_str, _) = meta
        .modified()
        .ok()
        .map(format_system_time)
        .unwrap_or_else(|| ("-".to_string(), 0));

    let file_type = detect_file_type(item_path, is_dir);
    let (size_str, folders_count, files_count) = if is_dir {
        ("Calculating...".to_string(), "Calculating...".to_string(), "Calculating...".to_string())
    } else {
        (format_size(meta.len()), String::new(), String::new())
    };
    let icon = icon_theme.icon_for_file(item_path, is_dir);

    FileDetails {
        name: name.into(),
        is_dir,
        is_disk: false,
        file_type: file_type.into(),
        location: location.into(),
        date_modified: date_str.into(),
        size: size_str.into(),
        folders_count: folders_count.into(),
        files_count: files_count.into(),
        free_space: "".into(),
        total_space: "".into(),
        used_space: "".into(),
        fs_type: "".into(),
        device: "".into(),
        disk_used_percent: 0.0,
        has_selection: true,
        icon,
    }
}

/// Removes a file, symlink, or directory recursively (never following symlinks).
pub fn remove_entry(path: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn split_name_for_suffix(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    match name.rfind('.') {
        Some(idx) if idx > 0 => (&name[..idx], &name[idx..]),
        _ => (name, ""),
    }
}

/// Returns a non-colliding destination path inside `dest_dir`.
pub fn unique_destination(dest_dir: &Path, name: &std::ffi::OsStr, is_dir: bool, copy_suffix: bool) -> std::path::PathBuf {
    let candidate = dest_dir.join(name);
    if fs::symlink_metadata(&candidate).is_err() {
        return candidate;
    }

    let name_str = name.to_string_lossy();
    let (stem, ext) = split_name_for_suffix(&name_str, is_dir);

    if copy_suffix {
        let first = dest_dir.join(format!("{stem} - Copy{ext}"));
        if fs::symlink_metadata(&first).is_err() {
            return first;
        }
        let mut n = 2usize;
        loop {
            let next = dest_dir.join(format!("{stem} - Copy ({n}){ext}"));
            if fs::symlink_metadata(&next).is_err() {
                return next;
            }
            n += 1;
        }
    } else {
        let mut n = 2usize;
        loop {
            let next = dest_dir.join(format!("{stem} ({n}){ext}"));
            if fs::symlink_metadata(&next).is_err() {
                return next;
            }
            n += 1;
        }
    }
}

/// Copies a file, symlink, or directory tree from `src` to `dest`.
pub fn copy_entry(src: &Path, dest: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        let target = fs::read_link(src)?;
        return std::os::unix::fs::symlink(target, dest);
    }
    if meta.file_type().is_dir() {
        if let (Ok(src_canon), Some(dest_parent)) = (fs::canonicalize(src), dest.parent()) {
            if let Ok(parent_canon) = fs::canonicalize(dest_parent) {
                if parent_canon == src_canon || parent_canon.starts_with(&src_canon) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "cannot copy a folder into itself",
                    ));
                }
            }
        }
        fs::create_dir_all(dest)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_entry(&entry.path(), &dest.join(entry.file_name()))?;
        }
        return Ok(());
    }
    fs::copy(src, dest)?;
    Ok(())
}

/// Moves `src` to `dest`, falling back to recursive copy + remove across filesystems.
pub fn move_entry(src: &Path, dest: &Path) -> std::io::Result<()> {
    if src == dest {
        return Ok(());
    }
    match fs::rename(src, dest) {
        Ok(()) => Ok(()),
        Err(err) if err.raw_os_error() == Some(libc::EXDEV) => {
            copy_entry(src, dest)?;
            remove_entry(src)
        }
        Err(err) => Err(err),
    }
}

/// Creates a symbolic link shortcut in `dest_dir` pointing to `target`.
pub fn create_shortcut(target: &Path, dest_dir: &Path) -> std::io::Result<std::path::PathBuf> {
    let base_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Shortcut".to_string());
    let shortcut_name = format!("{base_name} - Shortcut");
    let dest = unique_destination(dest_dir, std::ffi::OsStr::new(&shortcut_name), true, false);
    std::os::unix::fs::symlink(target, &dest)?;
    Ok(dest)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionsInfo {
    pub owner: String,
    pub group: String,
    pub mode: u32,
    pub owner_r: bool,
    pub owner_w: bool,
    pub owner_x: bool,
    pub group_r: bool,
    pub group_w: bool,
    pub group_x: bool,
    pub other_r: bool,
    pub other_w: bool,
    pub other_x: bool,
}

impl PermissionsInfo {
    pub fn octal_string(&self) -> String {
        format!("{:03o}", self.mode & 0o777)
    }

    pub fn from_flags(
        owner_r: bool,
        owner_w: bool,
        owner_x: bool,
        group_r: bool,
        group_w: bool,
        group_x: bool,
        other_r: bool,
        other_w: bool,
        other_x: bool,
        existing_mode: u32,
    ) -> u32 {
        let mut bits = existing_mode & !0o777;
        if owner_r { bits |= 0o400; }
        if owner_w { bits |= 0o200; }
        if owner_x { bits |= 0o100; }
        if group_r { bits |= 0o040; }
        if group_w { bits |= 0o020; }
        if group_x { bits |= 0o010; }
        if other_r { bits |= 0o004; }
        if other_w { bits |= 0o002; }
        if other_x { bits |= 0o001; }
        bits
    }
}

fn uid_name(uid: u32) -> String {
    let pw = unsafe { libc::getpwuid(uid) };
    if !pw.is_null() {
        let name_ptr = unsafe { (*pw).pw_name };
        if !name_ptr.is_null() {
            let cstr = unsafe { std::ffi::CStr::from_ptr(name_ptr) };
            if let Ok(s) = cstr.to_str() {
                return s.to_string();
            }
        }
    }
    uid.to_string()
}

fn gid_name(gid: u32) -> String {
    let gr = unsafe { libc::getgrgid(gid) };
    if !gr.is_null() {
        let name_ptr = unsafe { (*gr).gr_name };
        if !name_ptr.is_null() {
            let cstr = unsafe { std::ffi::CStr::from_ptr(name_ptr) };
            if let Ok(s) = cstr.to_str() {
                return s.to_string();
            }
        }
    }
    gid.to_string()
}

pub fn get_permissions(path: &Path) -> std::io::Result<PermissionsInfo> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path)?;
    let mode = meta.mode();
    Ok(PermissionsInfo {
        owner: uid_name(meta.uid()),
        group: gid_name(meta.gid()),
        mode,
        owner_r: (mode & 0o400) != 0,
        owner_w: (mode & 0o200) != 0,
        owner_x: (mode & 0o100) != 0,
        group_r: (mode & 0o040) != 0,
        group_w: (mode & 0o020) != 0,
        group_x: (mode & 0o010) != 0,
        other_r: (mode & 0o004) != 0,
        other_w: (mode & 0o002) != 0,
        other_x: (mode & 0o001) != 0,
    })
}

pub fn set_permissions_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o7777))
}

pub fn is_archive_path(path: &Path) -> bool {
    let lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    [
        ".zip", ".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz", ".tar.bz2", ".tbz2", ".tar.zst",
        ".7z",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

fn has_tool(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| dir.join(name).is_file())
}

/// Compresses `src` into `dest_dir` as a `.zip` (or `.tar.gz` fallback).
pub fn compress_entry(src: &Path, dest_dir: &Path) -> Result<std::path::PathBuf, String> {
    let parent = src.parent().unwrap_or(dest_dir);
    let base_name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "invalid item name".to_string())?;

    if has_tool("zip") {
        let candidate_name = format!("{base_name}.zip");
        let archive_path = unique_destination(dest_dir, std::ffi::OsStr::new(&candidate_name), false, false);
        let status = std::process::Command::new("zip")
            .arg("-r")
            .arg("-q")
            .arg(&archive_path)
            .arg(&base_name)
            .current_dir(parent)
            .status()
            .map_err(|e| format!("could not run zip: {e}"))?;
        if !status.success() {
            return Err("zip command failed".to_string());
        }
        return Ok(archive_path);
    }

    if has_tool("tar") {
        let candidate_name = format!("{base_name}.tar.gz");
        let archive_path = unique_destination(dest_dir, std::ffi::OsStr::new(&candidate_name), false, false);
        let status = std::process::Command::new("tar")
            .arg("-czf")
            .arg(&archive_path)
            .arg(&base_name)
            .current_dir(parent)
            .status()
            .map_err(|e| format!("could not run tar: {e}"))?;
        if !status.success() {
            return Err("tar command failed".to_string());
        }
        return Ok(archive_path);
    }

    Err("neither zip nor tar is installed".to_string())
}

/// Extracts `archive` into `dest_dir`.
pub fn extract_archive_here(archive: &Path, dest_dir: &Path) -> Result<(), String> {
    let lower = archive
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    if lower.ends_with(".zip") {
        let status = if has_tool("unzip") {
            std::process::Command::new("unzip")
                .arg("-o")
                .arg("-q")
                .arg(archive)
                .arg("-d")
                .arg(dest_dir)
                .status()
                .map_err(|e| format!("could not run unzip: {e}"))?
        } else if has_tool("bsdtar") {
            std::process::Command::new("bsdtar")
                .arg("-xf")
                .arg(archive)
                .arg("-C")
                .arg(dest_dir)
                .status()
                .map_err(|e| format!("could not run bsdtar: {e}"))?
        } else if has_tool("7z") {
            std::process::Command::new("7z")
                .arg("x")
                .arg("-y")
                .arg(format!("-o{}", dest_dir.display()))
                .arg(archive)
                .status()
                .map_err(|e| format!("could not run 7z: {e}"))?
        } else {
            return Err("no zip extraction tool found (unzip/bsdtar/7z)".to_string());
        };
        return if status.success() {
            Ok(())
        } else {
            Err("archive extraction failed".to_string())
        };
    }

    if lower.ends_with(".7z") {
        let status = std::process::Command::new("7z")
            .arg("x")
            .arg("-y")
            .arg(format!("-o{}", dest_dir.display()))
            .arg(archive)
            .status()
            .map_err(|e| format!("could not run 7z: {e}"))?;
        return if status.success() {
            Ok(())
        } else {
            Err("7z extraction failed".to_string())
        };
    }

    let status = std::process::Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dest_dir)
        .status()
        .map_err(|e| format!("could not run tar: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("tar extraction failed".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    #[test]
    fn test_format_size() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1024), "1 KB");
        assert_eq!(format_size(1536), "2 KB");
        assert_eq!(format_size(1024 * 1024), "1.0 MB");
        assert_eq!(format_size(1024 * 1024 * 1024), "1 GB");
        assert_eq!(format_size(1024 * 1024 * 1024 * 1024), "1 TB");
    }

    #[test]
    fn test_format_count() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(9), "9");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1000), "1,000");
        assert_eq!(format_count(12345), "12,345");
        assert_eq!(format_count(1000000), "1,000,000");
    }

    #[test]
    fn test_compute_dir_stats() {
        let temp_dir = std::env::temp_dir().join("folder_lab_test_dir_stats");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();

        // Initially empty
        let stats = compute_dir_stats(&temp_dir, || false).unwrap();
        assert_eq!(stats.dir_count, 0);
        assert_eq!(stats.file_count, 0);
        assert_eq!(stats.total_bytes, 0);

        // Add 2 files in root
        let mut f1 = File::create(temp_dir.join("f1.txt")).unwrap();
        f1.write_all(b"hello").unwrap();
        let mut f2 = File::create(temp_dir.join("f2.txt")).unwrap();
        f2.write_all(b"world!").unwrap();

        // Add 1 subdirectory with 1 file inside
        let sub = temp_dir.join("subdir");
        fs::create_dir(&sub).unwrap();
        let mut f3 = File::create(sub.join("f3.txt")).unwrap();
        f3.write_all(b"1234").unwrap();

        let stats = compute_dir_stats(&temp_dir, || false).unwrap();
        assert_eq!(stats.dir_count, 1);
        assert_eq!(stats.file_count, 3);
        assert_eq!(stats.total_bytes, 5 + 6 + 4);

        // Test cancellation
        let cancelled = compute_dir_stats(&temp_dir, || true);
        assert!(cancelled.is_none());

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_get_file_details_folder() {
        let temp_dir = std::env::temp_dir().join("folder_lab_test_details");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();

        let icon_theme = IconTheme::new();
        let details = get_file_details(&temp_dir, &icon_theme);
        assert!(details.has_selection);
        assert!(details.is_dir);
        assert_eq!(details.file_type.as_str(), "File folder");
        assert_eq!(details.size.as_str(), "Calculating...");
        assert_eq!(details.folders_count.as_str(), "Calculating...");
        assert_eq!(details.files_count.as_str(), "Calculating...");

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_copy_move_and_unique_destination() {
        let root = std::env::temp_dir().join(format!("folder_lab_test_copy_move_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir_all(src_dir.join("nested")).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();

        let file_a = src_dir.join("note.txt");
        fs::write(&file_a, b"hello").unwrap();
        fs::write(src_dir.join("nested/sub.txt"), b"world").unwrap();

        // Same-folder copy produces "- Copy" then "- Copy (2)"
        let copy1 = unique_destination(&src_dir, std::ffi::OsStr::new("note.txt"), false, true);
        assert_eq!(copy1.file_name().unwrap(), "note - Copy.txt");
        copy_entry(&file_a, &copy1).unwrap();

        let copy2 = unique_destination(&src_dir, std::ffi::OsStr::new("note.txt"), false, true);
        assert_eq!(copy2.file_name().unwrap(), "note - Copy (2).txt");

        // Recursive directory copy & move
        let copied_dir = dst_dir.join("nested");
        copy_entry(&src_dir.join("nested"), &copied_dir).unwrap();
        assert_eq!(fs::read_to_string(copied_dir.join("sub.txt")).unwrap(), "world");

        // Reject copying a directory into itself
        assert!(copy_entry(&src_dir, &src_dir.join("nested/self_copy")).is_err());

        // Move file
        let moved_file = dst_dir.join("note.txt");
        move_entry(&file_a, &moved_file).unwrap();
        assert!(!file_a.exists());
        assert_eq!(fs::read_to_string(&moved_file).unwrap(), "hello");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_permissions_and_shortcut_and_archive() {
        let root = std::env::temp_dir().join(format!("folder_lab_test_misc_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let file = root.join("script.sh");
        fs::write(&file, b"#!/bin/sh\necho ok\n").unwrap();

        let info = get_permissions(&file).unwrap();
        let new_mode = PermissionsInfo::from_flags(
            true, true, true, true, false, true, false, false, false, info.mode,
        );
        set_permissions_mode(&file, new_mode).unwrap();
        let updated = get_permissions(&file).unwrap();
        assert_eq!(updated.octal_string(), "750");
        assert!(updated.owner_x);

        let shortcut = create_shortcut(&file, &root).unwrap();
        assert!(fs::symlink_metadata(&shortcut).unwrap().file_type().is_symlink());

        assert!(is_archive_path(Path::new("demo.zip")));
        assert!(is_archive_path(Path::new("demo.tar.gz")));
        assert!(!is_archive_path(Path::new("demo.txt")));

        let archive = compress_entry(&file, &root).unwrap();
        assert!(archive.is_file());
        let extract_dir = root.join("extracted");
        fs::create_dir_all(&extract_dir).unwrap();
        extract_archive_here(&archive, &extract_dir).unwrap();
        assert!(extract_dir.join("script.sh").is_file());

        let _ = fs::remove_dir_all(&root);
    }
}
