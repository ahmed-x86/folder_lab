//! freedesktop.org / XDG integration.
//!
//! This module implements the parts of the desktop standards a file manager
//! needs to open files and pick an application:
//!
//! - XDG Base Directory Specification (`XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
//!   `XDG_DATA_DIRS`, `XDG_CONFIG_DIRS`).
//! - XDG User Directories (`user-dirs.dirs`).
//! - Desktop Entry Specification (`.desktop` files, `Exec` field codes).
//! - XDG MIME Applications (`mimeapps.list`, `defaults.list`) and
//!   shared-mime-info (`mime/globs2`, `mime/globs`).
//!
//! Everything is read from the user's real environment; nothing is hardcoded
//! to a specific distribution. Errors are returned as strings so the UI layer
//! can decide how to report them.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

// ── XDG base directories ────────────────────────────────────────────────────

fn non_empty_env(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty() && p.is_absolute())
}

pub fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

pub fn config_home() -> PathBuf {
    non_empty_env("XDG_CONFIG_HOME")
        .or_else(|| home_dir().map(|h| h.join(".config")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn config_dirs() -> Vec<PathBuf> {
    let value = env::var("XDG_CONFIG_DIRS").unwrap_or_else(|_| "/etc/xdg".into());
    value
        .split(':')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect()
}

pub fn data_home() -> PathBuf {
    non_empty_env("XDG_DATA_HOME")
        .or_else(|| home_dir().map(|h| h.join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn cache_home() -> PathBuf {
    non_empty_env("XDG_CACHE_HOME")
        .or_else(|| home_dir().map(|h| h.join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

#[allow(dead_code)]
pub fn state_home() -> PathBuf {
    non_empty_env("XDG_STATE_HOME")
        .or_else(|| home_dir().map(|h| h.join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn data_dirs() -> Vec<PathBuf> {
    let value = env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    value
        .split(':')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect()
}

// ── URIs, percent-encoding, and ISO-8601 timestamps ──────────────────────────

fn is_uri_path_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~')
}

/// Percent-encodes a filesystem path for `file://` URIs and `.trashinfo` `Path=`
/// fields, keeping `/` and RFC 3986 unreserved characters intact.
pub fn percent_encode_path_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if is_uri_path_unreserved(b) {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

pub fn percent_decode_bytes(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

pub fn file_uri_from_path(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir().map(|c| c.join(path)).unwrap_or_else(|_| path.to_path_buf())
    };
    let encoded = percent_encode_path_bytes(abs.as_os_str().as_bytes());
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

pub fn path_from_file_uri(uri: &str) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let rest = uri
        .strip_prefix("file://localhost/")
        .map(|s| format!("/{s}"))
        .or_else(|| uri.strip_prefix("file://").map(str::to_string))?;
    if !rest.starts_with('/') {
        return None;
    }
    let decoded = percent_decode_bytes(&rest);
    Some(PathBuf::from(OsString::from_vec(decoded)))
}

pub fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn format_iso8601_local(secs: i64) -> String {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::localtime_r(&secs, &mut tm);
    }
    let mut buf = [0u8; 32];
    let len = unsafe {
        libc::strftime(
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            b"%Y-%m-%dT%H:%M:%S\0".as_ptr() as *const libc::c_char,
            &tm,
        )
    };
    if len > 0 {
        String::from_utf8_lossy(&buf[..len]).into_owned()
    } else {
        "1970-01-01T00:00:00".to_string()
    }
}

pub fn format_iso8601_utc(secs: i64) -> String {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::gmtime_r(&secs, &mut tm);
    }
    let mut buf = [0u8; 32];
    let len = unsafe {
        libc::strftime(
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            b"%Y-%m-%dT%H:%M:%SZ\0".as_ptr() as *const libc::c_char,
            &tm,
        )
    };
    if len > 0 {
        String::from_utf8_lossy(&buf[..len]).into_owned()
    } else {
        "1970-01-01T00:00:00Z".to_string()
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Parses `YYYY-MM-DDTHH:MM:SS` (with optional fractional seconds and `Z` or `±HH:MM`).
pub fn parse_iso8601_timestamp(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date_part, time_part) = s.split_once('T').or_else(|| s.split_once('t'))?;
    let mut dp = date_part.split('-');
    let year: i64 = dp.next()?.parse().ok()?;
    let month: i64 = dp.next()?.parse().ok()?;
    let day: i64 = dp.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let (hms_frac, tz_offset_secs) = if let Some(core) = time_part.strip_suffix('Z').or_else(|| time_part.strip_suffix('z')) {
        (core, 0i64)
    } else if let Some(pos) = time_part.rfind('+').or_else(|| time_part.rfind('-')) {
        let (core, tz) = time_part.split_at(pos);
        let sign = if tz.starts_with('-') { -1i64 } else { 1i64 };
        let tz_body = &tz[1..];
        let (tzh, tzm) = if let Some((h, m)) = tz_body.split_once(':') {
            (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?)
        } else if tz_body.len() == 4 {
            (tz_body[..2].parse::<i64>().ok()?, tz_body[2..].parse::<i64>().ok()?)
        } else {
            return None;
        };
        (core, sign * (tzh * 3600 + tzm * 60))
    } else {
        (time_part, 0i64)
    };

    let hms = hms_frac.split('.').next().unwrap_or(hms_frac);
    let mut tp = hms.split(':');
    let hour: i64 = tp.next()?.parse().ok()?;
    let min: i64 = tp.next()?.parse().ok()?;
    let sec: i64 = tp.next()?.parse().ok()?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&min) || !(0..=60).contains(&sec) {
        return None;
    }

    let days = days_from_civil(year, month, day);
    Some(days * 86400 + hour * 3600 + min * 60 + sec - tz_offset_secs)
}

// ── XDG user directories ────────────────────────────────────────────────────

fn expand_home(value: &str) -> Option<PathBuf> {
    if let Some(rest) = value.strip_prefix("${HOME}") {
        home_dir().map(|h| h.join(rest.trim_start_matches('/')))
    } else if let Some(rest) = value.strip_prefix("$HOME") {
        home_dir().map(|h| h.join(rest.trim_start_matches('/')))
    } else if value.starts_with('/') {
        Some(PathBuf::from(value))
    } else {
        None
    }
}

/// Resolves an XDG user directory (`desktop`, `downloads`, `documents`,
/// `pictures`, `music`, `videos`, `templates`, `public`) from
/// `$XDG_CONFIG_HOME/user-dirs.dirs`, falling back to the English folder name
/// and finally to the home directory.
pub fn user_dir(kind: &str) -> PathBuf {
    let key = format!("XDG_{}_DIR", kind.to_ascii_uppercase());
    let file = config_home().join("user-dirs.dirs");
    if let Ok(text) = fs::read_to_string(&file) {
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    let value = v.trim().trim_matches('"');
                    if let Some(path) = expand_home(value) {
                        return path;
                    }
                }
            }
        }
    }

    let home = home_dir().unwrap_or_else(|| PathBuf::from("/home"));
    let english = match kind {
        "desktop" => "Desktop",
        "downloads" => "Downloads",
        "documents" => "Documents",
        "pictures" => "Pictures",
        "music" => "Music",
        "videos" => "Videos",
        "templates" => "Templates",
        "public" => "Public",
        _ => return home,
    };
    let candidate = home.join(english);
    if candidate.is_dir() {
        candidate
    } else {
        home
    }
}

// ── MIME types (shared-mime-info) ───────────────────────────────────────────

fn mime_globs() -> HashMap<String, String> {
    // suffix (".tar.gz") -> mime type. Higher-priority data directories win,
    // and within one file a higher glob weight wins.
    let mut weighted: HashMap<String, (i32, String)> = HashMap::new();

    let mut roots = vec![data_home()];
    roots.extend(data_dirs());

    for root in &roots {
        // globs2 carries weights, globs is the legacy fallback.
        for file in ["globs2", "globs"] {
            let Ok(text) = fs::read_to_string(root.join("mime").join(file)) else {
                continue;
            };
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let (weight, mime, glob) = if file == "globs2" {
                    let mut parts = line.splitn(3, ':');
                    (
                        parts.next().and_then(|w| w.parse::<i32>().ok()).unwrap_or(50),
                        parts.next().unwrap_or(""),
                        parts.next().unwrap_or(""),
                    )
                } else {
                    let mut parts = line.splitn(2, ':');
                    (50, parts.next().unwrap_or(""), parts.next().unwrap_or(""))
                };
                if mime.is_empty() {
                    continue;
                }
                let Some(suffix) = glob.strip_prefix('*') else {
                    continue;
                };
                if !suffix.starts_with('.') {
                    continue;
                }
                let suffix = suffix.to_ascii_lowercase();
                match weighted.get(&suffix) {
                    Some((existing, _)) if *existing >= weight => {}
                    _ => {
                        weighted.insert(suffix, (weight, mime.to_string()));
                    }
                }
            }
        }
    }

    weighted
        .into_iter()
        .map(|(suffix, (_, mime))| (suffix, mime))
        .collect()
}

fn fallback_mime(ext: &str) -> &'static str {
    match ext {
        "txt" | "log" | "md" => "text/plain",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "tar" => "application/x-tar",
        "gz" => "application/gzip",
        "xz" => "application/x-xz",
        "7z" => "application/x-7z-compressed",
        "json" => "application/json",
        "xml" => "application/xml",
        "html" | "htm" => "text/html",
        "sh" => "application/x-shellscript",
        _ => "application/octet-stream",
    }
}

/// MIME type of a path, using the shared-mime-info database and the standard
/// `inode/directory` type for folders.
pub fn mime_for_path(path: &Path) -> String {
    if path.is_dir() {
        return "inode/directory".into();
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let globs = mime_globs();

    // Longest suffix first, so ".tar.gz" beats ".gz".
    let parts: Vec<&str> = name.split('.').collect();
    for i in (1..parts.len()).rev() {
        let suffix = format!(".{}", parts[i..].join("."));
        if let Some(mime) = globs.get(&suffix) {
            return mime.clone();
        }
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    fallback_mime(&ext).to_string()
}

/// Human readable description from the MIME database (`<comment>` in
/// `$XDG_DATA_DIRS/mime/<type>.xml`), with the raw type as a fallback.
pub fn mime_description(mime: &str) -> String {
    let mut roots = vec![data_home()];
    roots.extend(data_dirs());
    for root in roots {
        let Ok(text) = fs::read_to_string(root.join("mime").join(format!("{mime}.xml"))) else {
            continue;
        };
        if let Some(start) = text.find("<comment>") {
            let rest = &text[start + "<comment>".len()..];
            if let Some(end) = rest.find("</comment>") {
                let comment = rest[..end].trim();
                if !comment.is_empty() {
                    return comment.to_string();
                }
            }
        }
    }
    mime.to_string()
}

// ── Desktop entries ────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct DesktopApp {
    /// Desktop file id, e.g. `org.gnome.Nautilus.desktop`.
    pub id: String,
    pub name: String,
    pub exec: String,
    pub icon: String,
    pub mime_types: Vec<String>,
    pub no_display: bool,
    pub terminal: bool,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct AppMatch {
    pub app: DesktopApp,
    pub is_default: bool,
    pub is_compatible: bool,
}

fn which(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let path = PathBuf::from(program);
        return path.is_file().then_some(path);
    }
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
}

fn collect_desktop_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_desktop_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("desktop") {
            out.push(path);
        }
    }
}

fn localized_name(map: &HashMap<String, String>) -> Option<String> {
    let locale = env::var("LC_MESSAGES")
        .or_else(|_| env::var("LANG"))
        .unwrap_or_default();
    let locale = locale.split('.').next().unwrap_or("");
    for candidate in [locale.to_string(), locale.split('_').next().unwrap_or("").to_string()] {
        if candidate.is_empty() {
            continue;
        }
        if let Some(value) = map.get(&format!("Name[{candidate}]")) {
            return Some(value.clone());
        }
    }
    map.get("Name").cloned()
}

fn parse_desktop_file(path: &Path, id: String) -> Option<DesktopApp> {
    let text = fs::read_to_string(path).ok()?;
    let mut values: HashMap<String, String> = HashMap::new();
    let mut in_main = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            values.insert(key.trim().to_string(), value.trim().to_string());
        }
    }

    if values.get("Type").map(String::as_str) != Some("Application") {
        return None;
    }
    if values.get("Hidden").map(String::as_str) == Some("true") {
        return None;
    }
    if let Some(try_exec) = values.get("TryExec") {
        if which(try_exec).is_none() {
            return None;
        }
    }

    let name = localized_name(&values)?;
    let exec = values.get("Exec")?.clone();
    let mime_types = values
        .get("MimeType")
        .map(|list| {
            list.split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();

    Some(DesktopApp {
        id,
        name,
        exec,
        icon: values.get("Icon").cloned().unwrap_or_default(),
        mime_types,
        no_display: values.get("NoDisplay").map(String::as_str) == Some("true"),
        terminal: values.get("Terminal").map(String::as_str) == Some("true"),
        path: path.to_path_buf(),
    })
}

/// All installed applications, following `$XDG_DATA_HOME` then
/// `$XDG_DATA_DIRS`, with higher-priority directories shadowing lower ones by
/// desktop file id.
pub fn desktop_apps() -> Vec<DesktopApp> {
    let mut files = Vec::new();
    let mut roots = vec![data_home()];
    roots.extend(data_dirs());
    for root in &roots {
        collect_desktop_files(&root.join("applications"), &mut files);
    }

    let mut seen: HashSet<String> = HashSet::new();
    let mut apps = Vec::new();
    for path in files {
        // The id is the path relative to applications/, with '/' -> '-'.
        let id = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| path.display().to_string());
        if !seen.insert(id.clone()) {
            continue;
        }
        if let Some(app) = parse_desktop_file(&path, id) {
            apps.push(app);
        }
    }
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
}

// ── mimeapps.list ─────────────────────────────────────────────────────────

#[derive(Default)]
struct MimeApps {
    defaults: HashMap<String, Vec<String>>,
    added: HashMap<String, Vec<String>>,
    removed: HashMap<String, Vec<String>>,
}

fn mimeapps_files() -> Vec<PathBuf> {
    let mut files = Vec::new();
    let desktops: Vec<String> = env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect();

    for desktop in &desktops {
        files.push(config_home().join(format!("{desktop}-mimeapps.list")));
    }
    files.push(config_home().join("mimeapps.list"));
    for dir in config_dirs() {
        for desktop in &desktops {
            files.push(dir.join(format!("{desktop}-mimeapps.list")));
        }
        files.push(dir.join("mimeapps.list"));
    }
    files.push(data_home().join("applications/mimeapps.list"));
    files.push(data_home().join("applications/defaults.list"));
    for dir in data_dirs() {
        files.push(dir.join("applications/mimeapps.list"));
        files.push(dir.join("applications/defaults.list"));
    }
    files
}

fn split_ids(value: &str) -> Vec<String> {
    value
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn mime_apps() -> MimeApps {
    let mut result = MimeApps::default();
    for file in mimeapps_files() {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let mut section = String::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].to_string();
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim().to_string();
            let ids = split_ids(value);
            match section.as_str() {
                "Default Applications" => {
                    // First file wins for defaults (highest priority).
                    result.defaults.entry(key).or_insert(ids);
                }
                "Added Associations" => {
                    result.added.entry(key).or_default().extend(ids);
                }
                "Removed Associations" => {
                    result.removed.entry(key).or_default().extend(ids);
                }
                _ => {}
            }
        }
    }
    result
}

/// Every installed app with its relation to `mime`: compatible handlers first
/// (default first), then the rest for the "show all" list.
pub fn app_choices(mime: &str) -> Vec<AppMatch> {
    let apps = desktop_apps();
    let by_id: HashMap<&str, &DesktopApp> = apps.iter().map(|a| (a.id.as_str(), a)).collect();
    let mime_apps = mime_apps();

    let default_id = mime_apps
        .defaults
        .get(mime)
        .and_then(|ids| ids.first())
        .cloned();
    let removed: HashSet<String> = mime_apps
        .removed
        .get(mime)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .collect();

    let mut ordered_ids: Vec<String> = Vec::new();
    if let Some(ids) = mime_apps.defaults.get(mime) {
        ordered_ids.extend(ids.iter().cloned());
    }
    if let Some(ids) = mime_apps.added.get(mime) {
        ordered_ids.extend(ids.iter().cloned());
    }
    for app in &apps {
        if app.mime_types.iter().any(|m| m == mime) {
            ordered_ids.push(app.id.clone());
        }
    }

    let mut seen: HashSet<String> = HashSet::new();
    let mut result = Vec::new();
    for id in ordered_ids {
        if removed.contains(&id) && Some(&id) != default_id.as_ref() {
            continue;
        }
        if !seen.insert(id.clone()) {
            continue;
        }
        if let Some(app) = by_id.get(id.as_str()) {
            result.push(AppMatch {
                app: (*app).clone(),
                is_default: Some(&id) == default_id.as_ref(),
                is_compatible: true,
            });
        }
    }

    let mut rest: Vec<&DesktopApp> = apps
        .iter()
        .filter(|a| !seen.contains(&a.id) && !a.no_display)
        .collect();
    rest.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    for app in rest {
        result.push(AppMatch {
            app: app.clone(),
            is_default: false,
            is_compatible: false,
        });
    }

    result
}

/// Default handler for `mime`, or the first app that declares it.
pub fn default_app_for(mime: &str) -> Option<DesktopApp> {
    app_choices(mime)
        .into_iter()
        .find(|m| m.is_compatible)
        .map(|m| m.app)
}

// ── Folder icons (`.directory`, Desktop Entry format) ─────────────────────

/// Reads `Icon=` from a folder's `.directory` file.
///
/// `.directory` files are Desktop Entry files that describe a folder itself,
/// which is how XDG desktops store a custom folder icon or display name.
pub fn folder_icon(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join(".directory")).ok()?;
    let mut in_main = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "Icon" {
                let value = value.trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

/// Rewrites a `.directory` body with `Icon=` set (or removed when `icon` is
/// `None`), preserving every other key and section.
fn update_directory_icon(text: &str, icon: Option<&str>) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_main = false;
    let mut seen_main = false;
    let mut wrote = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_main && !wrote {
                if let Some(icon) = icon {
                    out.push(format!("Icon={icon}"));
                }
                wrote = true;
            }
            in_main = trimmed == "[Desktop Entry]";
            seen_main |= in_main;
            out.push(line.to_string());
            continue;
        }
        if in_main {
            if let Some((key, _)) = trimmed.split_once('=') {
                if key.trim() == "Icon" {
                    if let Some(icon) = icon {
                        out.push(format!("Icon={icon}"));
                    }
                    wrote = true;
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }

    if in_main && !wrote {
        if let Some(icon) = icon {
            out.push(format!("Icon={icon}"));
        }
    } else if !seen_main {
        if !out.is_empty() && !out.last().is_some_and(|l| l.trim().is_empty()) {
            out.push(String::new());
        }
        out.push("[Desktop Entry]".into());
        if let Some(icon) = icon {
            out.push(format!("Icon={icon}"));
        }
    }

    let mut result = out.join("\n");
    result.push('\n');
    result
}

/// Sets (or clears) a folder's custom icon in its `.directory` file, written
/// atomically. Other keys in the file are kept.
pub fn set_folder_icon(dir: &Path, icon: Option<&str>) -> Result<(), String> {
    let path = dir.join(".directory");
    let text = fs::read_to_string(&path).unwrap_or_default();
    let updated = update_directory_icon(&text, icon);
    let tmp = path.with_extension("directory.tmp");
    fs::write(&tmp, updated).map_err(|err| format!("could not write {}: {err}", tmp.display()))?;
    fs::rename(&tmp, &path).map_err(|err| format!("could not replace {}: {err}", path.display()))
}

// ── Launching ─────────────────────────────────────────────────────────────

fn split_exec(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => in_quotes = !in_quotes,
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

fn expand_arg(
    arg: &str,
    path: &Path,
    app_name: &str,
    icon: &str,
    desktop_path: &Path,
) -> Vec<String> {
    if arg == "%i" {
        if icon.is_empty() {
            return Vec::new();
        }
        return vec!["--icon".into(), icon.into()];
    }

    let mut out = String::new();
    let mut used_path = false;
    let mut chars = arg.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some(code @ ('f' | 'F' | 'u' | 'U')) => {
                let _ = code;
                out.push_str(&path.to_string_lossy());
                used_path = true;
            }
            Some('c') => out.push_str(app_name),
            Some('k') => out.push_str(&desktop_path.to_string_lossy()),
            Some(_) => {}
            None => out.push('%'),
        }
    }
    let _ = used_path;
    vec![out]
}

fn build_exec(app: &DesktopApp, path: &Path) -> Result<Vec<String>, String> {
    let mut argv = Vec::new();
    for arg in split_exec(&app.exec) {
        argv.extend(expand_arg(
            &arg,
            path,
            &app.name,
            &app.icon,
            &app.path,
        ));
    }
    if argv.is_empty() {
        return Err(format!("{} has an empty Exec line", app.id));
    }
    Ok(argv)
}

fn terminal_wrap(argv: Vec<String>) -> Vec<String> {
    if let Some(terminal_exec) = which("xdg-terminal-exec") {
        let mut wrapped = vec![terminal_exec.to_string_lossy().into_owned()];
        wrapped.extend(argv);
        return wrapped;
    }
    if let Some(terminal) = env::var_os("TERMINAL") {
        let mut wrapped = vec![terminal.to_string_lossy().into_owned(), "-e".into()];
        wrapped.extend(argv);
        return wrapped;
    }
    argv
}

/// Launches a desktop app on `path`, expanding the Exec field codes.
pub fn launch_app(app: &DesktopApp, path: &Path) -> Result<(), String> {
    let mut argv = build_exec(app, path)?;
    if app.terminal {
        argv = terminal_wrap(argv);
    }
    let mut command = Command::new(&argv[0]);
    command.args(&argv[1..]);
    command
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("could not launch {}: {err}", app.name))
}

/// Opens `path` with its default application, falling back to `xdg-open` /
/// `gio open` when no desktop entry matches.
pub fn open_path(path: &Path) -> Result<(), String> {
    let mime = mime_for_path(path);
    if let Some(app) = default_app_for(&mime) {
        if launch_app(&app, path).is_ok() {
            return Ok(());
        }
    }

    if which("xdg-open").is_some() {
        return Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("could not run xdg-open: {err}"));
    }
    if which("gio").is_some() {
        return Command::new("gio")
            .arg("open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("could not run gio open: {err}"));
    }
    Err(format!("no application found to open {}", path.display()))
}

/// Opens a terminal window with its working directory set to `dir`.
pub fn open_in_terminal(dir: &Path) -> Result<(), String> {
    let target_dir = if dir.is_dir() {
        dir
    } else {
        dir.parent().unwrap_or(Path::new("/"))
    };

    if which("xdg-terminal-exec").is_some() {
        return Command::new("xdg-terminal-exec")
            .current_dir(target_dir)
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("could not run xdg-terminal-exec: {err}"));
    }

    if let Some(term) = env::var_os("TERMINAL") {
        let term_str = term.to_string_lossy();
        if !term_str.is_empty() && which(&term_str).is_some() {
            return Command::new(term_str.as_ref())
                .current_dir(target_dir)
                .spawn()
                .map(|_| ())
                .map_err(|err| format!("could not run {term_str}: {err}"));
        }
    }

    for candidate in [
        "konsole",
        "gnome-terminal",
        "xfce4-terminal",
        "kitty",
        "alacritty",
        "foot",
        "wezterm",
        "ghostty",
        "xterm",
    ] {
        if which(candidate).is_some() {
            let mut cmd = Command::new(candidate);
            if candidate == "konsole" {
                cmd.arg("--workdir").arg(target_dir);
            } else if candidate == "gnome-terminal" || candidate == "xfce4-terminal" {
                cmd.arg("--working-directory").arg(target_dir);
            } else {
                cmd.current_dir(target_dir);
            }
            return cmd
                .spawn()
                .map(|_| ())
                .map_err(|err| format!("could not run {candidate}: {err}"));
        }
    }

    Err("no terminal emulator found".to_string())
}

/// Launches a new Folder Lab window, optionally navigated to `dir`.
pub fn open_new_window(dir: Option<&Path>) -> Result<(), String> {
    let exe = env::current_exe().map_err(|err| format!("could not locate current executable: {err}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg("--new-window");
    if let Some(path) = dir {
        cmd.arg(path);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|err| format!("could not launch new window: {err}"))
}

// ── Setting the default application ──────────────────────────────────────

/// Rewrites a `mimeapps.list` body with `mime` mapped to `app_id` in
/// `[Default Applications]`, preserving every other line and section.
fn set_default_in_text(text: &str, mime: &str, app_id: &str) -> String {
    let entry = format!("{mime}={app_id};");
    let mut out: Vec<String> = Vec::new();
    let mut in_default = false;
    let mut replaced = false;
    let mut insert_at: Option<usize> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_default && !replaced {
                if let Some(index) = insert_at {
                    out.insert(index, entry.clone());
                    replaced = true;
                }
            }
            in_default = trimmed == "[Default Applications]";
            out.push(line.to_string());
            if in_default {
                insert_at = Some(out.len());
            }
            continue;
        }
        if in_default {
            if let Some((key, _)) = trimmed.split_once('=') {
                if key.trim() == mime {
                    out.push(entry.clone());
                    replaced = true;
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }

    if in_default && !replaced {
        if let Some(index) = insert_at {
            out.insert(index, entry.clone());
            replaced = true;
        }
    }

    if !replaced {
        if !out.is_empty() && !out.last().is_some_and(|l| l.trim().is_empty()) {
            out.push(String::new());
        }
        out.push("[Default Applications]".into());
        out.push(entry);
    }

    let mut result = out.join("\n");
    result.push('\n');
    result
}

/// Sets `app_id` as the default handler for `mime` in the user's
/// `$XDG_CONFIG_HOME/mimeapps.list` (written atomically).
pub fn set_default_app(mime: &str, app_id: &str) -> Result<(), String> {
    let dir = config_home();
    fs::create_dir_all(&dir).map_err(|err| format!("could not create {}: {err}", dir.display()))?;
    let path = dir.join("mimeapps.list");
    let text = fs::read_to_string(&path).unwrap_or_default();
    let updated = set_default_in_text(&text, mime, app_id);
    let tmp = path.with_extension("list.tmp");
    fs::write(&tmp, updated).map_err(|err| format!("could not write {}: {err}", tmp.display()))?;
    fs::rename(&tmp, &path).map_err(|err| format!("could not replace {}: {err}", path.display()))
}

// ── Tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_should_split_quoted_arguments() {
        assert_eq!(
            split_exec(r#"/usr/bin/app --name "My App" %f"#),
            vec!["/usr/bin/app", "--name", "My App", "%f"]
        );
    }

    #[test]
    fn exec_should_expand_field_codes() {
        let app = DesktopApp {
            id: "test.desktop".into(),
            name: "Test".into(),
            exec: r#"test --open %f %i %%"#.into(),
            icon: "test-icon".into(),
            mime_types: vec![],
            no_display: false,
            terminal: false,
            path: PathBuf::from("/usr/share/applications/test.desktop"),
        };
        let argv = build_exec(&app, Path::new("/tmp/a b.txt")).unwrap();
        assert_eq!(
            argv,
            vec!["test", "--open", "/tmp/a b.txt", "--icon", "test-icon", "%"]
        );
    }

    #[test]
    fn mimeapps_update_should_replace_an_existing_entry() {
        let text = "[Default Applications]\nimage/png=old.desktop;\n\n[Added Associations]\n";
        let updated = set_default_in_text(text, "image/png", "new.desktop");
        assert!(updated.contains("image/png=new.desktop;"));
        assert!(!updated.contains("old.desktop"));
        assert!(updated.contains("[Added Associations]"));
    }

    #[test]
    fn mimeapps_update_should_insert_into_an_existing_section() {
        let text = "[Default Applications]\ntext/plain=editor.desktop;\n[Added Associations]\n";
        let updated = set_default_in_text(text, "image/png", "viewer.desktop");
        let default_section = updated
            .split("[Added Associations]")
            .next()
            .unwrap();
        assert!(default_section.contains("image/png=viewer.desktop;"));
        assert!(!updated
            .split("[Added Associations]")
            .nth(1)
            .unwrap()
            .contains("image/png"));
    }

    #[test]
    fn mimeapps_update_should_create_the_section_when_missing() {
        let updated = set_default_in_text("", "image/png", "viewer.desktop");
        assert_eq!(
            updated,
            "[Default Applications]\nimage/png=viewer.desktop;\n"
        );
    }

    #[test]
    fn fallback_mime_should_cover_common_extensions() {
        assert_eq!(fallback_mime("jpg"), "image/jpeg");
        assert_eq!(fallback_mime("unknown-ext"), "application/octet-stream");
    }

    #[test]
    fn directory_icon_round_trip_keeps_other_keys() {
        let dir = std::env::temp_dir().join(format!(
            "folder_lab_directory_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        assert_eq!(folder_icon(&dir), None);
        set_folder_icon(&dir, Some("folder-pink")).unwrap();
        assert_eq!(folder_icon(&dir), Some("folder-pink".to_string()));

        fs::write(dir.join(".directory"), "[Desktop Entry]\nName=Keep me\nIcon=old\n").unwrap();
        set_folder_icon(&dir, Some("new-icon")).unwrap();
        let text = fs::read_to_string(dir.join(".directory")).unwrap();
        assert!(text.contains("Name=Keep me"));
        assert!(text.contains("Icon=new-icon"));
        assert!(!text.contains("Icon=old"));

        set_folder_icon(&dir, None).unwrap();
        assert_eq!(folder_icon(&dir), None);
        assert!(fs::read_to_string(dir.join(".directory"))
            .unwrap()
            .contains("Name=Keep me"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_uri_round_trip_handles_spaces_and_unicode() {
        let p = PathBuf::from("/tmp/my folder/ملف #1.txt");
        let uri = file_uri_from_path(&p);
        assert_eq!(uri, "file:///tmp/my%20folder/%D9%85%D9%84%D9%81%20%231.txt");
        assert_eq!(path_from_file_uri(&uri), Some(p));
    }

    #[test]
    fn iso8601_timestamp_round_trip_utc() {
        let ts = 1766430000;
        let formatted = format_iso8601_utc(ts);
        assert_eq!(parse_iso8601_timestamp(&formatted), Some(ts));
    }
}
