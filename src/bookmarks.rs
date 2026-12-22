//! External sidebar bookmark readers for KDE Dolphin and GNOME Files (GTK).
//!
//! Note: There is no freedesktop.org / XDG specification for sidebar pinned
//! folders. Each desktop environment stores them in its own format:
//! - KDE Dolphin / KIO: `$XDG_DATA_HOME/user-places.xbel` (XBEL XML)
//! - GNOME Files / GTK: `$XDG_CONFIG_HOME/gtk-3.0/bookmarks` and
//!   `$XDG_CONFIG_HOME/gtk-4.0/bookmarks` (URI + optional label per line)

use std::collections::HashSet;
use std::fs;
use std::io::BufReader;
use std::path::PathBuf;

use xml::reader::{EventReader, XmlEvent};

use crate::xdg;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalPin {
    pub name: String,
    pub path: PathBuf,
    pub source: &'static str,
}

fn attr_value(attrs: &[xml::attribute::OwnedAttribute], name: &str) -> Option<String> {
    attrs
        .iter()
        .find(|a| a.name.local_name == name)
        .map(|a| a.value.clone())
}

fn default_label_for_path(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Parses KDE's `user-places.xbel`, extracting visible user-pinned local folders.
pub fn parse_kde_user_places(xml_text: &str) -> Vec<ExternalPin> {
    struct EntryState {
        href: String,
        title: String,
        is_hidden: bool,
        is_system_item: bool,
        only_in_app: String,
    }

    let reader = EventReader::new(BufReader::new(xml_text.as_bytes()));
    let mut current: Option<EntryState> = None;
    let mut text_target: Option<&'static str> = None;
    let mut in_kde_meta = false;
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut pins = Vec::new();

    for event in reader {
        match event {
            Ok(XmlEvent::StartElement { name, attributes, .. }) => {
                let local = name.local_name.as_str();
                match local {
                    "bookmark" => {
                        current = Some(EntryState {
                            href: attr_value(&attributes, "href").unwrap_or_default(),
                            title: String::new(),
                            is_hidden: false,
                            is_system_item: false,
                            only_in_app: String::new(),
                        });
                    }
                    "title" if current.is_some() => text_target = Some("title"),
                    "metadata" if current.is_some() => {
                        in_kde_meta = attr_value(&attributes, "owner").as_deref()
                            == Some("http://www.kde.org");
                    }
                    "IsHidden" if current.is_some() && in_kde_meta => text_target = Some("is_hidden"),
                    "isSystemItem" if current.is_some() && in_kde_meta => {
                        text_target = Some("is_system_item")
                    }
                    "onlyInApp" if current.is_some() && in_kde_meta => {
                        text_target = Some("only_in_app")
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Characters(text)) | Ok(XmlEvent::CData(text)) => {
                if let (Some(entry), Some(target)) = (current.as_mut(), text_target) {
                    let trimmed = text.trim();
                    match target {
                        "title" => entry.title.push_str(&text),
                        "is_hidden" => {
                            if trimmed.eq_ignore_ascii_case("true") || trimmed == "1" {
                                entry.is_hidden = true;
                            }
                        }
                        "is_system_item" => {
                            if trimmed.eq_ignore_ascii_case("true") || trimmed == "1" {
                                entry.is_system_item = true;
                            }
                        }
                        "only_in_app" => entry.only_in_app.push_str(trimmed),
                        _ => {}
                    }
                }
            }
            Ok(XmlEvent::EndElement { name }) => {
                let local = name.local_name.as_str();
                match local {
                    "title" | "IsHidden" | "isSystemItem" | "onlyInApp" => text_target = None,
                    "metadata" => in_kde_meta = false,
                    "bookmark" => {
                        if let Some(entry) = current.take() {
                            let app_ok = entry.only_in_app.is_empty()
                                || entry.only_in_app.eq_ignore_ascii_case("dolphin");
                            if !entry.is_hidden && !entry.is_system_item && app_ok {
                                if let Some(path) = xdg::path_from_file_uri(&entry.href) {
                                    if seen.insert(path.clone()) {
                                        let title = entry.title.trim();
                                        let label = if title.is_empty() {
                                            default_label_for_path(&path)
                                        } else {
                                            title.to_string()
                                        };
                                        pins.push(ExternalPin {
                                            name: label,
                                            path,
                                            source: "kde",
                                        });
                                    }
                                }
                            }
                        }
                        in_kde_meta = false;
                        text_target = None;
                    }
                    _ => {}
                }
            }
            Err(_) => break,
            _ => {}
        }
    }

    pins
}

/// Parses GTK / GNOME Files `bookmarks` plain-text lines (`<uri> [label]`).
pub fn parse_gtk_bookmarks(text: &str) -> Vec<ExternalPin> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut pins = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (uri, custom_label) = match trimmed.split_once([' ', '\t']) {
            Some((u, rest)) => (u.trim(), rest.trim()),
            None => (trimmed, ""),
        };
        let Some(path) = xdg::path_from_file_uri(uri) else {
            continue;
        };
        if !seen.insert(path.clone()) {
            continue;
        }
        let name = if custom_label.is_empty() {
            default_label_for_path(&path)
        } else {
            custom_label.to_string()
        };
        pins.push(ExternalPin {
            name,
            path,
            source: "gnome",
        });
    }

    pins
}

pub fn load_kde_pins() -> Vec<ExternalPin> {
    let path = xdg::data_home().join("user-places.xbel");
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    parse_kde_user_places(&text)
        .into_iter()
        .filter(|pin| pin.path.is_dir())
        .collect()
}

pub fn load_gnome_pins() -> Vec<ExternalPin> {
    let cfg = xdg::config_home();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut result = Vec::new();

    for rel in ["gtk-3.0/bookmarks", "gtk-4.0/bookmarks"] {
        let Ok(text) = fs::read_to_string(cfg.join(rel)) else {
            continue;
        };
        for pin in parse_gtk_bookmarks(&text) {
            if pin.path.is_dir() && seen.insert(pin.path.clone()) {
                result.push(pin);
            }
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kde_places_parser_skips_system_hidden_and_virtual_items() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel>
  <bookmark href="file:///home/user">
    <title>Home</title>
    <info><metadata owner="http://www.kde.org"><isSystemItem>true</isSystemItem></metadata></info>
  </bookmark>
  <bookmark href="trash:/">
    <title>Trash</title>
    <info><metadata owner="http://www.kde.org"><isSystemItem>true</isSystemItem></metadata></info>
  </bookmark>
  <bookmark href="file:///mnt/data/Secret">
    <title>Hidden Pin</title>
    <info><metadata owner="http://www.kde.org"><IsHidden>true</IsHidden></metadata></info>
  </bookmark>
  <bookmark href="file:///mnt/data/Work%20Repo">
    <title>Work Repo</title>
    <info><metadata owner="http://www.kde.org"><isSystemItem>false</isSystemItem></metadata></info>
  </bookmark>
  <bookmark href="file:///mnt/data/OtherApp">
    <title>Gwenview Only</title>
    <info><metadata owner="http://www.kde.org"><onlyInApp>gwenview</onlyInApp></metadata></info>
  </bookmark>
</xbel>"#;

        let pins = parse_kde_user_places(xml);
        assert_eq!(pins.len(), 1);
        assert_eq!(pins[0].name, "Work Repo");
        assert_eq!(pins[0].path, PathBuf::from("/mnt/data/Work Repo"));
        assert_eq!(pins[0].source, "kde");
    }

    #[test]
    fn gtk_bookmarks_parser_handles_labels_spaces_and_remote_uris() {
        let text = "\
# comment
file:///home/ahmed/Projects
file:///mnt/data/My%20Videos My Videos
sftp://server/share Remote Share
file:///home/ahmed/Projects Duplicate
";

        let pins = parse_gtk_bookmarks(text);
        assert_eq!(pins.len(), 2);
        assert_eq!(pins[0].name, "Projects");
        assert_eq!(pins[0].path, PathBuf::from("/home/ahmed/Projects"));
        assert_eq!(pins[1].name, "My Videos");
        assert_eq!(pins[1].path, PathBuf::from("/mnt/data/My Videos"));
        assert_eq!(pins[1].source, "gnome");
    }
}
