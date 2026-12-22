//! freedesktop.org D-Bus desktop services:
//! - `org.freedesktop.FileManager1` (`/org/freedesktop/FileManager1`):
//!   `ShowItems`, `ShowFolders`, `ShowItemProperties`
//! - `org.freedesktop.Application` (`/io/github/ahmed_x86/folder_lab`):
//!   `Activate`, `Open`, `ActivateAction` (single-instance activation)

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use zbus::blocking::Connection;
use zbus::interface;
use zbus::zvariant::OwnedValue;

use crate::xdg;

pub const APP_BUS_NAME: &str = "io.github.ahmed-x86.folder_lab";
// D-Bus object paths do not allow '-', so '-' in the reverse-DNS ID maps to '_'.
pub const APP_OBJ_PATH: &str = "/io/github/ahmed_x86/folder_lab";
pub const FM1_BUS_NAME: &str = "org.freedesktop.FileManager1";
pub const FM1_OBJ_PATH: &str = "/org/freedesktop/FileManager1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbusCommand {
    Activate,
    OpenPaths(Vec<PathBuf>),
    NewWindow,
    ShowItems(Vec<PathBuf>),
    ShowFolders(Vec<PathBuf>),
    ShowItemProperties(Vec<PathBuf>),
}

/// Converts a `file://` URI or plain filesystem path into a local `PathBuf`.
pub fn uri_or_path_to_pathbuf(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("file://") {
        xdg::path_from_file_uri(trimmed)
    } else if trimmed.starts_with('/') {
        Some(PathBuf::from(trimmed))
    } else {
        std::env::current_dir().ok().map(|cwd| cwd.join(trimmed))
    }
}

fn parse_uri_list(uris: &[String]) -> Vec<PathBuf> {
    uris.iter()
        .filter_map(|u| uri_or_path_to_pathbuf(u))
        .collect()
}

struct FileManager1 {
    dispatch: std::sync::Arc<dyn Fn(DbusCommand) + Send + Sync>,
}

#[interface(name = "org.freedesktop.FileManager1")]
impl FileManager1 {
    fn show_items(&self, uris: Vec<String>, _startup_id: String) {
        let paths = parse_uri_list(&uris);
        if !paths.is_empty() {
            (self.dispatch)(DbusCommand::ShowItems(paths));
        }
    }

    fn show_folders(&self, uris: Vec<String>, _startup_id: String) {
        let paths = parse_uri_list(&uris);
        if !paths.is_empty() {
            (self.dispatch)(DbusCommand::ShowFolders(paths));
        }
    }

    fn show_item_properties(&self, uris: Vec<String>, _startup_id: String) {
        let paths = parse_uri_list(&uris);
        if !paths.is_empty() {
            (self.dispatch)(DbusCommand::ShowItemProperties(paths));
        }
    }
}

struct DesktopApplication {
    dispatch: std::sync::Arc<dyn Fn(DbusCommand) + Send + Sync>,
}

#[interface(name = "org.freedesktop.Application")]
impl DesktopApplication {
    fn activate(&self, _platform_data: HashMap<String, OwnedValue>) {
        (self.dispatch)(DbusCommand::Activate);
    }

    fn open(&self, uris: Vec<String>, _platform_data: HashMap<String, OwnedValue>) {
        let paths = parse_uri_list(&uris);
        if paths.is_empty() {
            (self.dispatch)(DbusCommand::Activate);
        } else {
            (self.dispatch)(DbusCommand::OpenPaths(paths));
        }
    }

    fn activate_action(
        &self,
        action_name: String,
        _parameter: Vec<OwnedValue>,
        _platform_data: HashMap<String, OwnedValue>,
    ) {
        if action_name == "new-window" {
            (self.dispatch)(DbusCommand::NewWindow);
        } else {
            (self.dispatch)(DbusCommand::Activate);
        }
    }
}

/// Attempts to forward CLI paths (or `Activate`) to an already running Folder Lab
/// instance over `org.freedesktop.Application`. Returns `true` if another instance
/// handled the request.
pub fn try_forward_to_running_instance(paths: &[PathBuf]) -> bool {
    let Ok(conn) = Connection::session() else {
        return false;
    };
    let platform_data: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();

    if paths.is_empty() {
        conn.call_method(
            Some(APP_BUS_NAME),
            APP_OBJ_PATH,
            Some("org.freedesktop.Application"),
            "Activate",
            &(platform_data,),
        )
        .is_ok()
    } else {
        let uris: Vec<String> = paths
            .iter()
            .map(|p| xdg::file_uri_from_path(Path::new(p)))
            .collect();
        conn.call_method(
            Some(APP_BUS_NAME),
            APP_OBJ_PATH,
            Some("org.freedesktop.Application"),
            "Open",
            &(uris, platform_data),
        )
        .is_ok()
    }
}

/// Starts the background session D-Bus connection hosting `org.freedesktop.Application`
/// and `org.freedesktop.FileManager1`. Fails silently if no session bus is available.
pub fn start_dbus_services(dispatch: impl Fn(DbusCommand) + Send + Sync + 'static) {
    let dispatch = std::sync::Arc::new(dispatch);
    std::thread::spawn(move || {
        let Ok(conn) = Connection::session() else {
            return;
        };

        let app_iface = DesktopApplication {
            dispatch: dispatch.clone(),
        };
        let fm1_iface = FileManager1 {
            dispatch: dispatch.clone(),
        };

        let _ = conn.object_server().at(APP_OBJ_PATH, app_iface);
        let _ = conn.object_server().at(FM1_OBJ_PATH, fm1_iface);
        let _ = conn.request_name(APP_BUS_NAME);
        let _ = conn.request_name(FM1_BUS_NAME);

        // Keep the connection object alive for the lifetime of the process.
        loop {
            std::thread::park();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_file_uris_and_local_paths() {
        assert_eq!(
            uri_or_path_to_pathbuf("file:///tmp/my%20file.txt"),
            Some(PathBuf::from("/tmp/my file.txt"))
        );
        assert_eq!(
            uri_or_path_to_pathbuf("/var/log"),
            Some(PathBuf::from("/var/log"))
        );
        assert_eq!(uri_or_path_to_pathbuf("   "), None);
    }

    #[test]
    fn dbus_bus_names_and_object_paths_are_valid() {
        assert!(zbus::names::BusName::try_from(APP_BUS_NAME).is_ok());
        assert!(zbus::zvariant::ObjectPath::try_from(APP_OBJ_PATH).is_ok());
        assert!(zbus::names::BusName::try_from(FM1_BUS_NAME).is_ok());
        assert!(zbus::zvariant::ObjectPath::try_from(FM1_OBJ_PATH).is_ok());
    }
}
