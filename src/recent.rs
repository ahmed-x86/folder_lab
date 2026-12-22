//! freedesktop.org Recent Files Specification implementation.
//! https://specifications.freedesktop.org/recent-file-spec/latest/
//!
//! Reads and writes `$XDG_DATA_HOME/recently-used.xbel` (XBEL 1.0 with
//! `bookmark` and `mime` namespaces), supports adding/updating bookmarks,
//! removing entries, clearing history, and listing/filtering bookmark groups.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use xml::reader::{EventReader, XmlEvent};

use crate::xdg;

const NS_BOOKMARK: &str = "http://www.freedesktop.org/standards/desktop-bookmarks";
const NS_MIME: &str = "http://www.freedesktop.org/standards/shared-mime-info";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentApplication {
    pub name: String,
    pub exec: String,
    pub modified: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentBookmark {
    pub href: String,
    pub path: Option<PathBuf>,
    pub title: String,
    pub desc: Option<String>,
    pub added: String,
    pub modified: String,
    pub visited: String,
    pub modified_ts: i64,
    pub mime_type: String,
    pub groups: Vec<String>,
    pub applications: Vec<RecentApplication>,
    pub is_private: bool,
}

pub fn recently_used_path() -> PathBuf {
    xdg::data_home().join("recently-used.xbel")
}

fn attr_value(attrs: &[xml::attribute::OwnedAttribute], name: &str) -> Option<String> {
    attrs
        .iter()
        .find(|a| a.name.local_name == name)
        .map(|a| a.value.clone())
}

pub fn parse_xbel(xml_text: &str) -> Vec<RecentBookmark> {
    let reader = EventReader::new(BufReader::new(xml_text.as_bytes()));
    let mut bookmarks = Vec::new();
    let mut current: Option<RecentBookmark> = None;
    let mut text_target: Option<&'static str> = None;
    let mut in_freedesk_meta = false;
    let mut in_groups = false;
    let mut in_apps = false;

    for event in reader {
        match event {
            Ok(XmlEvent::StartElement { name, attributes, .. }) => {
                let local = name.local_name.as_str();
                match local {
                    "bookmark" => {
                        let href = attr_value(&attributes, "href").unwrap_or_default();
                        let added = attr_value(&attributes, "added").unwrap_or_default();
                        let modified = attr_value(&attributes, "modified").unwrap_or_default();
                        let visited = attr_value(&attributes, "visited").unwrap_or_default();
                        let modified_ts = xdg::parse_iso8601_timestamp(&modified)
                            .or_else(|| xdg::parse_iso8601_timestamp(&visited))
                            .or_else(|| xdg::parse_iso8601_timestamp(&added))
                            .unwrap_or(0);
                        let path = xdg::path_from_file_uri(&href);
                        let fallback_title = path
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| href.clone());
                        current = Some(RecentBookmark {
                            href,
                            path,
                            title: fallback_title,
                            desc: None,
                            added,
                            modified,
                            visited,
                            modified_ts,
                            mime_type: String::new(),
                            groups: Vec::new(),
                            applications: Vec::new(),
                            is_private: false,
                        });
                    }
                    "title" if current.is_some() => text_target = Some("title"),
                    "desc" if current.is_some() => text_target = Some("desc"),
                    "metadata" if current.is_some() => {
                        in_freedesk_meta = attr_value(&attributes, "owner").as_deref()
                            == Some("http://freedesktop.org");
                    }
                    "mime-type" if current.is_some() && in_freedesk_meta => {
                        if let (Some(bm), Some(ty)) = (current.as_mut(), attr_value(&attributes, "type")) {
                            bm.mime_type = ty;
                        }
                    }
                    "groups" if current.is_some() && in_freedesk_meta => in_groups = true,
                    "group" if current.is_some() && in_groups => text_target = Some("group"),
                    "applications" if current.is_some() && in_freedesk_meta => in_apps = true,
                    "application" if current.is_some() && in_apps => {
                        if let Some(bm) = current.as_mut() {
                            let app_name = attr_value(&attributes, "name").unwrap_or_default();
                            let exec = attr_value(&attributes, "exec").unwrap_or_default();
                            let mod_time = attr_value(&attributes, "modified").unwrap_or_default();
                            let count = attr_value(&attributes, "count")
                                .and_then(|c| c.parse::<u32>().ok())
                                .unwrap_or(1);
                            if !app_name.is_empty() {
                                bm.applications.push(RecentApplication {
                                    name: app_name,
                                    exec,
                                    modified: mod_time,
                                    count,
                                });
                            }
                        }
                    }
                    "private" if current.is_some() && in_freedesk_meta => {
                        if let Some(bm) = current.as_mut() {
                            bm.is_private = true;
                        }
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Characters(text)) | Ok(XmlEvent::CData(text)) => {
                if let (Some(bm), Some(target)) = (current.as_mut(), text_target) {
                    let trimmed = text.trim();
                    match target {
                        "title" if !trimmed.is_empty() => bm.title = trimmed.to_string(),
                        "desc" => {
                            let existing = bm.desc.get_or_insert_with(String::new);
                            existing.push_str(&text);
                        }
                        "group" if !trimmed.is_empty() => {
                            if !bm.groups.iter().any(|g| g == trimmed) {
                                bm.groups.push(trimmed.to_string());
                            }
                        }
                        _ => {}
                    }
                }
            }
            Ok(XmlEvent::EndElement { name }) => {
                let local = name.local_name.as_str();
                match local {
                    "title" | "desc" | "group" => text_target = None,
                    "groups" => in_groups = false,
                    "applications" => in_apps = false,
                    "metadata" => in_freedesk_meta = false,
                    "bookmark" => {
                        if let Some(bm) = current.take() {
                            if !bm.href.is_empty() {
                                bookmarks.push(bm);
                            }
                        }
                        in_freedesk_meta = false;
                        in_groups = false;
                        in_apps = false;
                        text_target = None;
                    }
                    _ => {}
                }
            }
            Err(_) => break,
            _ => {}
        }
    }

    bookmarks.sort_by(|a, b| b.modified_ts.cmp(&a.modified_ts));
    bookmarks
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn render_xbel(bookmarks: &[RecentBookmark]) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<xbel version=\"1.0\"\n      xmlns:bookmark=\"{NS_BOOKMARK}\"\n      xmlns:mime=\"{NS_MIME}\">\n"
    ));

    for bm in bookmarks {
        out.push_str(&format!(
            "  <bookmark href=\"{}\" added=\"{}\" modified=\"{}\" visited=\"{}\">\n",
            xml_escape(&bm.href),
            xml_escape(&bm.added),
            xml_escape(&bm.modified),
            xml_escape(&bm.visited),
        ));
        if !bm.title.is_empty() {
            out.push_str(&format!("    <title>{}</title>\n", xml_escape(&bm.title)));
        }
        if let Some(desc) = &bm.desc {
            if !desc.is_empty() {
                out.push_str(&format!("    <desc>{}</desc>\n", xml_escape(desc)));
            }
        }
        out.push_str("    <info>\n");
        out.push_str("      <metadata owner=\"http://freedesktop.org\">\n");
        if !bm.mime_type.is_empty() {
            out.push_str(&format!(
                "        <mime:mime-type type=\"{}\"/>\n",
                xml_escape(&bm.mime_type)
            ));
        }
        if !bm.groups.is_empty() {
            out.push_str("        <bookmark:groups>\n");
            for group in &bm.groups {
                out.push_str(&format!(
                    "          <bookmark:group>{}</bookmark:group>\n",
                    xml_escape(group)
                ));
            }
            out.push_str("        </bookmark:groups>\n");
        }
        if !bm.applications.is_empty() {
            out.push_str("        <bookmark:applications>\n");
            for app in &bm.applications {
                out.push_str(&format!(
                    "          <bookmark:application name=\"{}\" exec=\"{}\" modified=\"{}\" count=\"{}\"/>\n",
                    xml_escape(&app.name),
                    xml_escape(&app.exec),
                    xml_escape(&app.modified),
                    app.count
                ));
            }
            out.push_str("        </bookmark:applications>\n");
        }
        if bm.is_private {
            out.push_str("        <bookmark:private/>\n");
        }
        out.push_str("      </metadata>\n");
        out.push_str("    </info>\n");
        out.push_str("  </bookmark>\n");
    }

    out.push_str("</xbel>\n");
    out
}

fn load_from_path(path: &Path) -> Vec<RecentBookmark> {
    match fs::read_to_string(path) {
        Ok(text) => parse_xbel(&text),
        Err(_) => Vec::new(),
    }
}

fn save_to_path(path: &Path, bookmarks: &[RecentBookmark]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension(format!("xbel.tmp.{}", std::process::id()));
    let content = render_xbel(bookmarks);
    {
        let mut f = File::create(&tmp)
            .map_err(|e| format!("could not create {}: {e}", tmp.display()))?;
        let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
        f.write_all(content.as_bytes())
            .map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    }
    fs::rename(&tmp, path).map_err(|e| format!("could not replace {}: {e}", path.display()))
}

pub fn load_recent_files() -> Vec<RecentBookmark> {
    load_from_path(&recently_used_path())
}

pub fn bookmark_groups(entries: &[RecentBookmark]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for entry in entries {
        for g in &entry.groups {
            if !g.is_empty() {
                set.insert(g.clone());
            }
        }
    }
    set.into_iter().collect()
}

/// Suggests standard desktop bookmark groups from a MIME type in addition to `"FolderLab"`.
pub fn default_groups_for_mime(mime: &str) -> Vec<String> {
    let mut groups = vec!["FolderLab".to_string()];
    let category = if mime.starts_with("image/") {
        Some("Graphics")
    } else if mime.starts_with("audio/") {
        Some("Audio")
    } else if mime.starts_with("video/") {
        Some("Video")
    } else if mime.starts_with("text/") || mime == "application/json" || mime == "application/xml" {
        Some("Development")
    } else if mime == "application/pdf" || mime.contains("document") || mime.contains("spreadsheet") || mime.contains("presentation") {
        Some("Office")
    } else {
        None
    };
    if let Some(cat) = category {
        groups.push(cat.to_string());
    }
    groups
}

fn record_in_path(
    xbel_path: &Path,
    file_path: &Path,
    mime_type: &str,
    app_name: &str,
    exec: &str,
    groups: &[String],
) -> Result<(), String> {
    let mut bookmarks = load_from_path(xbel_path);
    let href = xdg::file_uri_from_path(file_path);
    let now_ts = xdg::now_unix_secs();
    let now = xdg::format_iso8601_utc(now_ts);
    let title = file_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| href.clone());

    if let Some(existing) = bookmarks.iter_mut().find(|b| b.href == href) {
        existing.modified = now.clone();
        existing.visited = now.clone();
        existing.modified_ts = now_ts;
        if existing.mime_type.is_empty() && !mime_type.is_empty() {
            existing.mime_type = mime_type.to_string();
        }
        for g in groups {
            if !g.is_empty() && !existing.groups.iter().any(|eg| eg == g) {
                existing.groups.push(g.clone());
            }
        }
        if let Some(app) = existing.applications.iter_mut().find(|a| a.name == app_name) {
            app.count = app.count.saturating_add(1);
            app.modified = now;
            if !exec.is_empty() {
                app.exec = exec.to_string();
            }
        } else if !app_name.is_empty() {
            existing.applications.push(RecentApplication {
                name: app_name.to_string(),
                exec: exec.to_string(),
                modified: now,
                count: 1,
            });
        }
    } else {
        let applications = if app_name.is_empty() {
            Vec::new()
        } else {
            vec![RecentApplication {
                name: app_name.to_string(),
                exec: exec.to_string(),
                modified: now.clone(),
                count: 1,
            }]
        };
        bookmarks.push(RecentBookmark {
            href,
            path: Some(file_path.to_path_buf()),
            title,
            desc: None,
            added: now.clone(),
            modified: now.clone(),
            visited: now,
            modified_ts: now_ts,
            mime_type: mime_type.to_string(),
            groups: groups.to_vec(),
            applications,
            is_private: false,
        });
    }

    bookmarks.sort_by(|a, b| b.modified_ts.cmp(&a.modified_ts));
    save_to_path(xbel_path, &bookmarks)
}

pub fn record_recent_file(
    file_path: &Path,
    mime_type: &str,
    app_name: &str,
    exec: &str,
) -> Result<(), String> {
    let groups = default_groups_for_mime(mime_type);
    record_in_path(&recently_used_path(), file_path, mime_type, app_name, exec, &groups)
}

fn remove_in_path(xbel_path: &Path, target: &str) -> Result<bool, String> {
    let mut bookmarks = load_from_path(xbel_path);
    let target_uri = if target.starts_with("file://") {
        target.to_string()
    } else {
        xdg::file_uri_from_path(Path::new(target))
    };
    let before = bookmarks.len();
    bookmarks.retain(|b| b.href != target && b.href != target_uri);
    let removed = bookmarks.len() != before;
    if removed {
        save_to_path(xbel_path, &bookmarks)?;
    }
    Ok(removed)
}

pub fn remove_recent_file(href_or_path: &str) -> Result<bool, String> {
    remove_in_path(&recently_used_path(), href_or_path)
}

fn clear_in_path(xbel_path: &Path, group_filter: Option<&str>) -> Result<(), String> {
    let mut bookmarks = load_from_path(xbel_path);
    match group_filter {
        Some(group) if !group.is_empty() => {
            bookmarks.retain(|b| !b.groups.iter().any(|g| g == group));
        }
        _ => bookmarks.clear(),
    }
    save_to_path(xbel_path, &bookmarks)
}

pub fn clear_recent_files(group_filter: Option<&str>) -> Result<(), String> {
    clear_in_path(&recently_used_path(), group_filter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xbel_round_trip_preserves_groups_apps_and_mime() {
        let root = std::env::temp_dir().join(format!("folder_lab_recent_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let xbel = root.join("recently-used.xbel");
        let file = root.join("notes & specs.md");

        let groups = vec!["FolderLab".to_string(), "Development".to_string()];
        record_in_path(&xbel, &file, "text/markdown", "Folder Lab", "folder-lab %u", &groups).unwrap();
        record_in_path(&xbel, &file, "text/markdown", "Folder Lab", "folder-lab %u", &groups).unwrap();

        let loaded = load_from_path(&xbel);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].mime_type, "text/markdown");
        assert_eq!(loaded[0].groups, vec!["FolderLab", "Development"]);
        assert_eq!(loaded[0].applications.len(), 1);
        assert_eq!(loaded[0].applications[0].count, 2);
        assert_eq!(loaded[0].path.as_deref(), Some(file.as_path()));
        assert_eq!(bookmark_groups(&loaded), vec!["Development", "FolderLab"]);

        assert!(remove_in_path(&xbel, &file.to_string_lossy()).unwrap());
        assert!(load_from_path(&xbel).is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn clear_with_group_only_removes_matching_group() {
        let root = std::env::temp_dir().join(format!("folder_lab_recent_clear_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let xbel = root.join("recently-used.xbel");

        record_in_path(&xbel, &root.join("a.png"), "image/png", "App", "app %u", &["Graphics".into()]).unwrap();
        record_in_path(&xbel, &root.join("b.pdf"), "application/pdf", "App", "app %u", &["Office".into()]).unwrap();

        clear_in_path(&xbel, Some("Graphics")).unwrap();
        let loaded = load_from_path(&xbel);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].title, "b.pdf");

        let _ = fs::remove_dir_all(&root);
    }
}
