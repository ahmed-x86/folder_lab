//! freedesktop.org Desktop Notifications Specification client over D-Bus.
//! https://specifications.freedesktop.org/notification-spec/latest/
//!
//! Sends desktop notifications with action buttons (`open` / `undo`) and
//! dispatches `ActionInvoked` callbacks back to the main Slint event loop.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use zbus::blocking::Connection;
use zbus::zvariant::Value;

#[derive(Debug, Clone)]
pub enum NotificationAction {
    OpenFolder(PathBuf),
    UndoTrash(Vec<PathBuf>),
}

#[derive(Debug, Clone)]
pub struct NotificationRequest {
    pub summary: String,
    pub body: String,
    pub icon: String,
    pub actions: Vec<(&'static str, &'static str, NotificationAction)>,
}

/// Builds the wire `actions` array expected by `org.freedesktop.Notifications.Notify`
/// (`[id1, label1, id2, label2, ...]`).
pub fn format_notify_actions(
    actions: &[(&'static str, &'static str, NotificationAction)],
) -> Vec<String> {
    let mut out = Vec::with_capacity(actions.len() * 2);
    for (id, label, _) in actions {
        out.push((*id).to_string());
        out.push((*label).to_string());
    }
    out
}

pub struct Notifier {
    tx: std::sync::mpsc::Sender<NotificationRequest>,
}

impl Notifier {
    pub fn start(on_action: impl Fn(NotificationAction) + Send + Sync + 'static) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<NotificationRequest>();
        let pending: Arc<Mutex<HashMap<(u32, String), NotificationAction>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let on_action = Arc::new(on_action);

        let pending_send = pending.clone();
        std::thread::spawn(move || {
            let Ok(conn) = Connection::session() else {
                // Consume requests silently when no session D-Bus is present.
                while rx.recv().is_ok() {}
                return;
            };

            // Listen for ActionInvoked / NotificationClosed signals on a helper thread.
            let pending_listen = pending_send.clone();
            let on_action_listen = on_action.clone();
            let conn_listen = conn.clone();
            std::thread::spawn(move || {
                let Ok(proxy) = zbus::blocking::Proxy::new(
                    &conn_listen,
                    "org.freedesktop.Notifications",
                    "/org/freedesktop/Notifications",
                    "org.freedesktop.Notifications",
                ) else {
                    return;
                };
                let Ok(iter) = proxy.receive_signal("ActionInvoked") else {
                    return;
                };
                for msg in iter {
                    if let Ok((id, action_key)) = msg.body().deserialize::<(u32, String)>() {
                        let maybe_action = pending_listen
                            .lock()
                            .ok()
                            .and_then(|mut map| map.remove(&(id, action_key)));
                        if let Some(action) = maybe_action {
                            on_action_listen(action);
                        }
                    }
                }
            });

            while let Ok(req) = rx.recv() {
                let action_strings = format_notify_actions(&req.actions);
                let action_refs: Vec<&str> = action_strings.iter().map(String::as_str).collect();
                let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
                hints.insert("desktop-entry", Value::from("io.github.ahmed-x86.folder_lab"));

                let res = conn.call_method(
                    Some("org.freedesktop.Notifications"),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "Notify",
                    &(
                        "Folder Lab",
                        0u32,
                        req.icon.as_str(),
                        req.summary.as_str(),
                        req.body.as_str(),
                        action_refs,
                        hints,
                        5000i32,
                    ),
                );
                if let Ok(reply) = res {
                    if let Ok(notif_id) = reply.body().deserialize::<u32>() {
                        if !req.actions.is_empty() {
                            if let Ok(mut map) = pending_send.lock() {
                                if map.len() > 64 {
                                    map.clear();
                                }
                                for (key, _, act) in req.actions {
                                    map.insert((notif_id, key.to_string()), act);
                                }
                            }
                        }
                    }
                }
            }
        });

        Self { tx }
    }

    pub fn notify(&self, req: NotificationRequest) {
        let _ = self.tx.send(req);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notify_actions_formats_id_label_pairs() {
        let actions = vec![
            (
                "open",
                "Open folder",
                NotificationAction::OpenFolder(PathBuf::from("/tmp")),
            ),
            (
                "undo",
                "Undo",
                NotificationAction::UndoTrash(vec![PathBuf::from("/tmp/a.txt")]),
            ),
        ];
        assert_eq!(
            format_notify_actions(&actions),
            vec!["open", "Open folder", "undo", "Undo"]
        );
    }
}
