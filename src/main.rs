slint::include_modules!();

mod bookmarks;
mod config;
mod dbus_service;
mod item_details;
mod fs_ops;
mod icon_theme;
mod nav;
mod notifications;
mod recent;
mod thumbnails;
mod trash;
mod xdg;

use std::cell::RefCell;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::config::{Config, CustomColors, ThemeChoice};
use crate::fs_ops::{
    collect_disks, compress_entry, copy_entry, create_shortcut, disk_space,
    extract_archive_here, format_size, format_system_time, get_file_details,
    get_permissions, is_archive_path, move_entry, read_directory, remove_entry,
    set_permissions_mode, sort_entries, unique_destination, PermissionsInfo,
};
use crate::icon_theme::IconTheme;
use crate::nav::{NavState, NavTarget};

impl From<ThemeChoice> for ThemePreference {
    fn from(choice: ThemeChoice) -> Self {
        match choice {
            ThemeChoice::System => Self::System,
            ThemeChoice::Light => Self::Light,
            ThemeChoice::Dark => Self::Dark,
            ThemeChoice::Latte => Self::Latte,
            ThemeChoice::Frappe => Self::Frappe,
            ThemeChoice::Macchiato => Self::Macchiato,
            ThemeChoice::Mocha => Self::Mocha,
            ThemeChoice::WhiteDark => Self::WhiteDark,
            ThemeChoice::BlackLight => Self::BlackLight,
            ThemeChoice::BlueAccent => Self::BlueAccent,
            ThemeChoice::ButterCream => Self::ButterCream,
            ThemeChoice::MintCream => Self::MintCream,
            ThemeChoice::OliveGrove => Self::OliveGrove,
            ThemeChoice::VioletGrid => Self::VioletGrid,
            ThemeChoice::VioletNight => Self::VioletNight,
            ThemeChoice::Android13 => Self::Android13,
            ThemeChoice::Nord => Self::Nord,
            ThemeChoice::Dracula => Self::Dracula,
            ThemeChoice::Gruvbox => Self::Gruvbox,
            ThemeChoice::TokyoNight => Self::TokyoNight,
            ThemeChoice::Rose => Self::Rose,
            ThemeChoice::AmoledBlack => Self::AmoledBlack,
            ThemeChoice::OceanTeal => Self::OceanTeal,
            ThemeChoice::Sunset => Self::Sunset,
            ThemeChoice::Forest => Self::Forest,
            ThemeChoice::Sakura => Self::Sakura,
            ThemeChoice::Custom => Self::Custom,
        }
    }
}

impl From<ThemePreference> for ThemeChoice {
    fn from(preference: ThemePreference) -> Self {
        match preference {
            ThemePreference::System => Self::System,
            ThemePreference::Light => Self::Light,
            ThemePreference::Dark => Self::Dark,
            ThemePreference::Latte => Self::Latte,
            ThemePreference::Frappe => Self::Frappe,
            ThemePreference::Macchiato => Self::Macchiato,
            ThemePreference::Mocha => Self::Mocha,
            ThemePreference::WhiteDark => Self::WhiteDark,
            ThemePreference::BlackLight => Self::BlackLight,
            ThemePreference::BlueAccent => Self::BlueAccent,
            ThemePreference::ButterCream => Self::ButterCream,
            ThemePreference::MintCream => Self::MintCream,
            ThemePreference::OliveGrove => Self::OliveGrove,
            ThemePreference::VioletGrid => Self::VioletGrid,
            ThemePreference::VioletNight => Self::VioletNight,
            ThemePreference::Android13 => Self::Android13,
            ThemePreference::Nord => Self::Nord,
            ThemePreference::Dracula => Self::Dracula,
            ThemePreference::Gruvbox => Self::Gruvbox,
            ThemePreference::TokyoNight => Self::TokyoNight,
            ThemePreference::Rose => Self::Rose,
            ThemePreference::AmoledBlack => Self::AmoledBlack,
            ThemePreference::OceanTeal => Self::OceanTeal,
            ThemePreference::Sunset => Self::Sunset,
            ThemePreference::Forest => Self::Forest,
            ThemePreference::Sakura => Self::Sakura,
            ThemePreference::Custom => Self::Custom,
        }
    }
}

// ─── View mode <-> settings.conf helpers ───────────────────────────────────

fn view_mode_key(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::ExtraLargeIcons => "extra-large-icons",
        ViewMode::LargeIcons => "large-icons",
        ViewMode::MediumIcons => "medium-icons",
        ViewMode::SmallIcons => "small-icons",
        ViewMode::List => "list",
        ViewMode::Details => "details",
        ViewMode::Tiles => "tiles",
        ViewMode::Content => "content",
    }
}

fn view_mode_from_key(key: &str) -> Option<ViewMode> {
    match key.trim().to_ascii_lowercase().as_str() {
        "extra-large-icons" => Some(ViewMode::ExtraLargeIcons),
        "large-icons" => Some(ViewMode::LargeIcons),
        "medium-icons" => Some(ViewMode::MediumIcons),
        "small-icons" => Some(ViewMode::SmallIcons),
        "list" => Some(ViewMode::List),
        "details" => Some(ViewMode::Details),
        "tiles" => Some(ViewMode::Tiles),
        "content" => Some(ViewMode::Content),
        _ => None,
    }
}

fn is_icon_view_mode(mode: ViewMode) -> bool {
    matches!(
        mode,
        ViewMode::ExtraLargeIcons
            | ViewMode::LargeIcons
            | ViewMode::MediumIcons
            | ViewMode::SmallIcons
    )
}

fn default_icon_size_for(mode: ViewMode) -> u16 {
    match mode {
        ViewMode::ExtraLargeIcons => 256,
        ViewMode::LargeIcons => 96,
        ViewMode::SmallIcons => 16,
        _ => 48,
    }
}

fn view_mode_for_icon_size(size: u16) -> ViewMode {
    if size >= 160 {
        ViewMode::ExtraLargeIcons
    } else if size >= 80 {
        ViewMode::LargeIcons
    } else if size >= 32 {
        ViewMode::MediumIcons
    } else {
        ViewMode::SmallIcons
    }
}

/// Parse the hex colours typed on the Settings → Theme page.
fn parse_hex(value: &str) -> Option<Color> {
    let digits = value.trim().trim_start_matches('#');
    let expand = |hex: &str| -> Option<u8> {
        if hex.len() == 2 {
            u8::from_str_radix(hex, 16).ok()
        } else if hex.len() == 1 {
            u8::from_str_radix(&hex.repeat(2), 16).ok()
        } else {
            None
        }
    };
    let (r, g, b) = match digits.len() {
        3 => (
            expand(&digits[0..1])?,
            expand(&digits[1..2])?,
            expand(&digits[2..3])?,
        ),
        6 => (
            expand(&digits[0..2])?,
            expand(&digits[2..4])?,
            expand(&digits[4..6])?,
        ),
        _ => return None,
    };
    Some(Color::from_argb_u8(0xff, r, g, b))
}

fn color_to_hex(color: Color) -> String {
    let c = color.to_argb_u8();
    format!("#{:02x}{:02x}{:02x}", c.red, c.green, c.blue)
}

fn apply_custom_hexes(ui: &AppWindow) {
    let theme = ui.global::<Theme>();

    let hex = theme.get_custom_bg_hex().to_string();
    theme.set_custom_bg(parse_hex(&hex).unwrap_or_else(|| theme.get_custom_bg()));
    let hex = theme.get_custom_sidebar_hex().to_string();
    theme.set_custom_sidebar(parse_hex(&hex).unwrap_or_else(|| theme.get_custom_sidebar()));
    let hex = theme.get_custom_ribbon_hex().to_string();
    theme.set_custom_ribbon(parse_hex(&hex).unwrap_or_else(|| theme.get_custom_ribbon()));
    let hex = theme.get_custom_field_hex().to_string();
    theme.set_custom_field(parse_hex(&hex).unwrap_or_else(|| theme.get_custom_field()));
    let hex = theme.get_custom_accent_hex().to_string();
    theme.set_custom_accent(parse_hex(&hex).unwrap_or_else(|| theme.get_custom_accent()));
    let hex = theme.get_custom_text_hex().to_string();
    theme.set_custom_text(parse_hex(&hex).unwrap_or_else(|| theme.get_custom_text()));
    let hex = theme.get_custom_text_secondary_hex().to_string();
    theme.set_custom_text_secondary(
        parse_hex(&hex).unwrap_or_else(|| theme.get_custom_text_secondary()),
    );
    let hex = theme.get_custom_border_hex().to_string();
    theme.set_custom_border(parse_hex(&hex).unwrap_or_else(|| theme.get_custom_border()));
    let hex = theme.get_custom_icon_tint_hex().to_string();
    theme.set_custom_icon_tint(parse_hex(&hex).unwrap_or_else(|| theme.get_custom_icon_tint()));
}

fn custom_from_ui(ui: &AppWindow) -> CustomColors {
    let theme = ui.global::<Theme>();
    let field = |hex: slint::SharedString, color: Color| -> String {
        let text = hex.to_string();
        if parse_hex(&text).is_some() {
            text
        } else {
            color_to_hex(color)
        }
    };
    CustomColors {
        bg: field(theme.get_custom_bg_hex(), theme.get_custom_bg()),
        sidebar: field(theme.get_custom_sidebar_hex(), theme.get_custom_sidebar()),
        ribbon: field(theme.get_custom_ribbon_hex(), theme.get_custom_ribbon()),
        field: field(theme.get_custom_field_hex(), theme.get_custom_field()),
        accent: field(theme.get_custom_accent_hex(), theme.get_custom_accent()),
        text: field(theme.get_custom_text_hex(), theme.get_custom_text()),
        text_secondary: field(
            theme.get_custom_text_secondary_hex(),
            theme.get_custom_text_secondary(),
        ),
        border: field(theme.get_custom_border_hex(), theme.get_custom_border()),
        icon_tint: field(theme.get_custom_icon_tint_hex(), theme.get_custom_icon_tint()),
    }
}

fn build_sidebar_pins(
    local_paths: &[String],
    include_kde: bool,
    include_gnome: bool,
) -> ModelRc<PinnedFolder> {
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let mut rows: Vec<PinnedFolder> = Vec::new();

    for p in local_paths {
        let pb = PathBuf::from(p);
        if !seen.insert(pb.clone()) {
            continue;
        }
        let name = pb
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| p.clone());
        rows.push(PinnedFolder {
            name: name.into(),
            path: p.as_str().into(),
            source: "local".into(),
        });
    }

    if include_kde {
        for pin in bookmarks::load_kde_pins() {
            if seen.insert(pin.path.clone()) {
                rows.push(PinnedFolder {
                    name: pin.name.into(),
                    path: pin.path.to_string_lossy().into_owned().into(),
                    source: pin.source.into(),
                });
            }
        }
    }

    if include_gnome {
        for pin in bookmarks::load_gnome_pins() {
            if seen.insert(pin.path.clone()) {
                rows.push(PinnedFolder {
                    name: pin.name.into(),
                    path: pin.path.to_string_lossy().into_owned().into(),
                    source: pin.source.into(),
                });
            }
        }
    }

    ModelRc::new(VecModel::from(rows))
}

fn sync_sidebar_pins(ui: &AppWindow, local_paths: &[String]) {
    ui.set_pinned_folders(build_sidebar_pins(
        local_paths,
        ui.get_import_kde_pins(),
        ui.get_import_gnome_pins(),
    ));
}

fn refresh_trash_count(ui: &AppWindow) {
    ui.set_trash_count(trash::list_trash().len() as i32);
}

fn save_from_ui(ui: &AppWindow) {
    let preference = ui.global::<Theme>().get_preference();
    let icon_size = ui.get_icon_size().round().clamp(16.0, 256.0) as u16;
    let list_size = ui.get_list_size().round().clamp(12.0, 48.0) as u16;
    let pinned_model = ui.get_pinned_folders();
    let pinned_folders = (0..pinned_model.row_count())
        .filter_map(|i| pinned_model.row_data(i))
        .filter(|p| p.source.as_str() == "local")
        .map(|p| p.path.to_string())
        .collect();
    let config = Config {
        theme: ThemeChoice::from(preference),
        view_mode: view_mode_key(ui.get_view_mode()).to_string(),
        icon_size,
        list_size,
        tabs_enabled: ui.get_tabs_enabled(),
        thumbnails_enabled: ui.get_thumbnails_enabled(),
        sidebar_drives_enabled: ui.get_sidebar_drives_enabled(),
        import_kde_pins: ui.get_import_kde_pins(),
        import_gnome_pins: ui.get_import_gnome_pins(),
        custom: custom_from_ui(ui),
        pinned_folders,
    };
    if let Err(err) = config.save() {
        eprintln!("folder-lab: could not save settings: {err}");
    }
}

#[derive(Clone)]
enum PendingConfirm {
    PermanentDelete(Vec<PathBuf>),
    PermanentTrashDelete(Vec<trash::TrashItem>),
    EmptyTrash,
}

fn entry_path(ui: &AppWindow, entry: &FileEntry) -> PathBuf {
    if !entry.path.is_empty() {
        PathBuf::from(entry.path.as_str())
    } else {
        PathBuf::from(ui.get_current_path().to_string()).join(entry.name.to_string())
    }
}

fn sync_selected_count(ui: &AppWindow) -> i32 {
    if ui.get_browse_state() == BrowseState::Home {
        let count = if ui.get_selected_index() >= 0 { 1 } else { 0 };
        ui.set_selected_count(count);
        return count;
    }
    let files = ui.get_files();
    let mut count = 0i32;
    for i in 0..files.row_count() {
        if let Some(row) = files.row_data(i) {
            if row.selected {
                count += 1;
            }
        }
    }
    if count == 0 && ui.get_selected_index() >= 0 {
        count = 1;
    }
    ui.set_selected_count(count);
    count
}

fn clear_all_selection(ui: &AppWindow) {
    let files = ui.get_files();
    if let Some(vec_model) = files.as_any().downcast_ref::<VecModel<FileEntry>>() {
        for i in 0..vec_model.row_count() {
            if let Some(mut row) = vec_model.row_data(i) {
                if row.selected {
                    row.selected = false;
                    vec_model.set_row_data(i, row);
                }
            }
        }
    }
    ui.set_selected_index(-1);
    ui.set_selected_count(0);
}

fn select_single_item(ui: &AppWindow, target_idx: i32) {
    let files = ui.get_files();
    if let Some(vec_model) = files.as_any().downcast_ref::<VecModel<FileEntry>>() {
        for i in 0..vec_model.row_count() {
            if let Some(mut row) = vec_model.row_data(i) {
                let want = i as i32 == target_idx;
                if row.selected != want {
                    row.selected = want;
                    vec_model.set_row_data(i, row);
                }
            }
        }
    }
    ui.set_selected_index(target_idx);
    sync_selected_count(ui);
}

fn selected_indices(ui: &AppWindow) -> Vec<usize> {
    let files = ui.get_files();
    let mut out = Vec::new();
    for i in 0..files.row_count() {
        if let Some(row) = files.row_data(i) {
            if row.selected {
                out.push(i);
            }
        }
    }
    if out.is_empty() {
        let sel = ui.get_selected_index();
        if sel >= 0 && (sel as usize) < files.row_count() {
            out.push(sel as usize);
        }
    }
    out
}

fn selected_paths(ui: &AppWindow) -> Vec<PathBuf> {
    let files = ui.get_files();
    selected_indices(ui)
        .into_iter()
        .filter_map(|i| files.row_data(i))
        .map(|entry| entry_path(ui, &entry))
        .collect()
}

// ─── Clipboard state for cut/copy/paste ──────────────────────────────────────

#[derive(Default)]
struct ClipboardState {
    paths: Vec<PathBuf>,
    is_cut: bool,
}

fn sync_clipboard_markers(ui: &AppWindow, clipboard: &ClipboardState) {
    let files = ui.get_files();
    let Some(vec_model) = files.as_any().downcast_ref::<VecModel<FileEntry>>() else {
        return;
    };
    let count = vec_model.row_count();
    for i in 0..count {
        let Some(mut row) = vec_model.row_data(i) else { continue };
        let matched = !row.path.is_empty()
            && clipboard
                .paths
                .iter()
                .any(|p| p.as_os_str() == std::ffi::OsStr::new(row.path.as_str()));
        let want_cut = matched && clipboard.is_cut;
        let want_copied = matched && !clipboard.is_cut;
        if row.is_cut != want_cut || row.is_copied != want_copied {
            row.is_cut = want_cut;
            row.is_copied = want_copied;
            vec_model.set_row_data(i, row);
        }
    }
}

// ─── Tab state management ────────────────────────────────────────────────────

struct TabState {
    nav: NavState,
    selected_recent_group: String,
    selected_index: i32,
}

impl TabState {
    fn new(initial: NavTarget) -> Self {
        Self {
            nav: NavState::new(initial),
            selected_recent_group: String::new(),
            selected_index: -1,
        }
    }

    fn title(&self) -> String {
        match self.nav.current() {
            NavTarget::Home => "This PC".to_string(),
            NavTarget::Trash => "Trash".to_string(),
            NavTarget::Recent => "Recent".to_string(),
            NavTarget::Directory(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| p.to_string_lossy().into_owned()),
        }
    }
}

struct TabManager {
    tabs: Vec<TabState>,
    active: usize,
}

impl TabManager {
    fn new(initial: NavTarget) -> Self {
        Self {
            tabs: vec![TabState::new(initial)],
            active: 0,
        }
    }

    fn current(&self) -> &TabState {
        &self.tabs[self.active]
    }

    fn current_mut(&mut self) -> &mut TabState {
        &mut self.tabs[self.active]
    }

    fn push(&mut self, target: NavTarget) {
        self.current_mut().nav.push(target);
    }

    fn go_back(&mut self) -> Option<NavTarget> {
        self.current_mut().nav.go_back().cloned()
    }

    fn go_forward(&mut self) -> Option<NavTarget> {
        self.current_mut().nav.go_forward().cloned()
    }

    fn open_new_tab(&mut self, target: NavTarget) {
        self.tabs.push(TabState::new(target));
        self.active = self.tabs.len() - 1;
    }

    fn close_tab(&mut self, index: usize) -> Option<NavTarget> {
        if self.tabs.len() <= 1 || index >= self.tabs.len() {
            return None;
        }
        self.tabs.remove(index);
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        } else if index < self.active {
            self.active -= 1;
        }
        Some(self.current().nav.current().clone())
    }

    fn switch_to(&mut self, index: usize) -> Option<NavTarget> {
        if index >= self.tabs.len() || index == self.active {
            return None;
        }
        self.active = index;
        Some(self.current().nav.current().clone())
    }

    fn sync_ui(&self, ui: &AppWindow) {
        let items: Vec<TabItem> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| TabItem {
                title: t.title().into(),
                is_active: i == self.active,
            })
            .collect();
        ui.set_tabs(ModelRc::new(VecModel::from(items)));
        let nav = &self.current().nav;
        ui.set_can_go_back(nav.can_back());
        ui.set_can_go_forward(nav.can_forward());
    }
}

// ─── Apply a directory (or home) to the UI ──────────────────────────────────

fn empty_file_details() -> FileDetails {
    FileDetails {
        name: "".into(),
        is_dir: false,
        is_disk: false,
        file_type: "".into(),
        location: "".into(),
        date_modified: "".into(),
        size: "".into(),
        folders_count: "".into(),
        files_count: "".into(),
        free_space: "".into(),
        total_space: "".into(),
        used_space: "".into(),
        fs_type: "".into(),
        device: "".into(),
        disk_used_percent: 0.0,
        has_selection: false,
        icon: slint::Image::default(),
    }
}

fn get_disk_details(disk: &DiskInfo) -> FileDetails {
    let mount = disk.mount.to_string();
    let (total_str, free_str, used_str, used_pct) = if let Some((total, free)) = disk_space(&mount) {
        let used = total.saturating_sub(free);
        let pct = if total > 0 {
            ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
        } else {
            disk.used
        };
        (format_size(total), format_size(free), format_size(used), pct)
    } else {
        (disk.total.to_string(), "-".to_string(), "-".to_string(), disk.used)
    };

    let fs_display = disk.fs.to_string();
    let file_type = if fs_display.is_empty() {
        "Local Disk".to_string()
    } else {
        format!("Local Disk ({})", fs_display)
    };

    FileDetails {
        name: disk.title.clone(),
        is_dir: false,
        is_disk: true,
        file_type: file_type.into(),
        location: disk.mount.clone(),
        date_modified: "-".into(),
        size: total_str.clone().into(),
        folders_count: "".into(),
        files_count: "".into(),
        free_space: free_str.into(),
        total_space: total_str.into(),
        used_space: used_str.into(),
        fs_type: fs_display.into(),
        device: disk.device.clone(),
        disk_used_percent: used_pct,
        has_selection: true,
        icon: disk.icon.clone(),
    }
}

fn current_display_thumb_px(ui: &AppWindow) -> u32 {
    match ui.get_view_mode() {
        ViewMode::ExtraLargeIcons
        | ViewMode::LargeIcons
        | ViewMode::MediumIcons
        | ViewMode::SmallIcons => (ui.get_icon_size().round() as i32).clamp(24, 256) as u32,
        ViewMode::Tiles => 64,
        ViewMode::Content => ((ui.get_list_size() * 3.0).round() as i32).clamp(48, 144) as u32,
        ViewMode::List | ViewMode::Details => {
            (ui.get_list_size().round() as i32).clamp(24, 64) as u32
        }
    }
}

fn spawn_thumbnail_loader(
    ui: &AppWindow,
    entries: &[FileEntry],
    thumb_gen: &Arc<AtomicU64>,
) {
    let gen = thumb_gen.fetch_add(1, Ordering::SeqCst) + 1;
    if !ui.get_thumbnails_enabled() {
        return;
    }
    let target_px = current_display_thumb_px(ui);

    let targets: Vec<(usize, PathBuf)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.is_dir && !e.path.is_empty())
        .map(|(idx, e)| (idx, PathBuf::from(e.path.as_str())))
        .collect();

    if targets.is_empty() {
        return;
    }

    let gen_clone = thumb_gen.clone();
    let ui_weak = ui.as_weak();
    std::thread::spawn(move || {
        for (idx, path) in targets {
            if gen_clone.load(Ordering::SeqCst) != gen {
                return;
            }
            if let Some((w, h, rgba)) = thumbnails::load_thumbnail_rgba_for_display(&path, target_px) {
                if gen_clone.load(Ordering::SeqCst) != gen {
                    return;
                }
                let gen_inner = gen_clone.clone();
                let path_str = path.to_string_lossy().into_owned();
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    if gen_inner.load(Ordering::SeqCst) != gen {
                        return;
                    }
                    let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&rgba, w, h);
                    let img = slint::Image::from_rgba8(buf);
                    let files = ui.get_files();
                    if let Some(vec_model) = files.as_any().downcast_ref::<VecModel<FileEntry>>() {
                        if let Some(mut row) = vec_model.row_data(idx) {
                            if row.path.as_str() == path_str {
                                row.icon = img.clone();
                                vec_model.set_row_data(idx, row);
                            }
                        }
                    }
                    if ui.get_selected_index() == idx as i32 {
                        let mut details = ui.get_selected_details();
                        if details.has_selection && !details.is_disk {
                            details.icon = img;
                            ui.set_selected_details(details);
                        }
                    }
                });
            }
        }
    });
}

fn apply_directory(
    ui: &AppWindow,
    path: &Path,
    show_hidden: bool,
    folder_calc_gen: &Arc<AtomicU64>,
    thumb_gen: &Arc<AtomicU64>,
    icon_theme: &IconTheme,
    clipboard: &ClipboardState,
) {
    let sort_field = ui.get_sort_field();
    let sort_order = ui.get_sort_order();
    let (state, entries) = read_directory(path, show_hidden, sort_field, sort_order, icon_theme);
    spawn_thumbnail_loader(ui, &entries, thumb_gen);
    ui.set_files(ModelRc::new(VecModel::from(entries)));
    sync_clipboard_markers(ui, clipboard);
    ui.set_browse_state(state);
    ui.set_selected_index(-1);
    ui.set_selected_count(0);
    ui.set_current_path(path.to_string_lossy().as_ref().into());
    update_details_for_selection(ui, folder_calc_gen, icon_theme);
    update_nav_buttons(ui);
}

fn apply_home(
    ui: &AppWindow,
    folder_calc_gen: &Arc<AtomicU64>,
    thumb_gen: &Arc<AtomicU64>,
    icon_theme: &IconTheme,
) {
    thumb_gen.fetch_add(1, Ordering::SeqCst);
    ui.set_files(ModelRc::new(VecModel::from(vec![])));
    ui.set_browse_state(BrowseState::Home);
    ui.set_selected_index(-1);
    ui.set_selected_count(0);
    ui.set_current_path(SharedString::from(""));
    update_details_for_selection(ui, folder_calc_gen, icon_theme);
    update_nav_buttons(ui);
}

fn apply_trash(
    ui: &AppWindow,
    trash_items: &Rc<RefCell<Vec<trash::TrashItem>>>,
    folder_calc_gen: &Arc<AtomicU64>,
    thumb_gen: &Arc<AtomicU64>,
    icon_theme: &IconTheme,
) {
    thumb_gen.fetch_add(1, Ordering::SeqCst);
    let items = trash::list_trash();
    let mut entries: Vec<FileEntry> = items
        .iter()
        .map(|item| {
            let icon = icon_theme.icon_for_file(&item.trashed_file_path, item.is_dir);
            let date_str = if item.deletion_timestamp > 0 {
                let mut tm: libc::tm = unsafe { std::mem::zeroed() };
                unsafe { libc::localtime_r(&item.deletion_timestamp, &mut tm) };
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
                    String::from_utf8_lossy(&buf[..len]).into_owned()
                } else {
                    item.deletion_date.clone()
                }
            } else {
                item.deletion_date.clone()
            };
            let orig_parent = item
                .original_path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            FileEntry {
                name: item.display_name.clone().into(),
                path: item.trashed_file_path.to_string_lossy().into_owned().into(),
                is_dir: item.is_dir,
                size: if item.is_dir {
                    String::new()
                } else {
                    format_size(item.size_bytes)
                }
                .into(),
                size_bytes: item.size_bytes as i32,
                date_modified: date_str.into(),
                date_timestamp: item.deletion_timestamp as i32,
                file_type: orig_parent.into(),
                is_hidden: false,
                is_cut: false,
                is_copied: false,
                selected: false,
                icon,
            }
        })
        .collect();
    sort_entries(&mut entries, ui.get_sort_field(), ui.get_sort_order());
    ui.set_trash_count(items.len() as i32);
    *trash_items.borrow_mut() = items;

    ui.set_files(ModelRc::new(VecModel::from(entries)));
    ui.set_browse_state(BrowseState::Trash);
    ui.set_selected_index(-1);
    ui.set_selected_count(0);
    ui.set_current_path(SharedString::from(""));
    update_details_for_selection(ui, folder_calc_gen, icon_theme);
    update_nav_buttons(ui);
}

fn apply_recent(
    ui: &AppWindow,
    recent_items: &Rc<RefCell<Vec<recent::RecentBookmark>>>,
    folder_calc_gen: &Arc<AtomicU64>,
    thumb_gen: &Arc<AtomicU64>,
    icon_theme: &IconTheme,
    clipboard: &ClipboardState,
) {
    let all = recent::load_recent_files();
    let groups: Vec<SharedString> = recent::bookmark_groups(&all)
        .into_iter()
        .map(SharedString::from)
        .collect();
    ui.set_recent_groups(ModelRc::new(VecModel::from(groups)));

    let selected_group = ui.get_selected_recent_group().to_string();
    let group_still_exists = selected_group.is_empty()
        || all.iter().any(|b| b.groups.iter().any(|g| g == &selected_group));
    let active_group = if group_still_exists {
        selected_group
    } else {
        ui.set_selected_recent_group("".into());
        String::new()
    };

    let mut entries = Vec::new();
    let mut filtered = Vec::new();
    for bm in all {
        if !active_group.is_empty() && !bm.groups.iter().any(|g| g == &active_group) {
            continue;
        }
        let Some(ref path) = bm.path else {
            continue;
        };
        if !path.exists() {
            continue;
        }
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        let is_dir = meta.is_dir();
        let len = meta.len();
        let (date_str, date_secs) = if bm.modified_ts > 0 {
            let mut tm: libc::tm = unsafe { std::mem::zeroed() };
            unsafe { libc::localtime_r(&bm.modified_ts, &mut tm) };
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
                (String::from_utf8_lossy(&buf[..len]).into_owned(), bm.modified_ts)
            } else {
                meta.modified()
                    .ok()
                    .map(format_system_time)
                    .unwrap_or_else(|| ("-".to_string(), 0))
            }
        } else {
            meta.modified()
                .ok()
                .map(format_system_time)
                .unwrap_or_else(|| ("-".to_string(), 0))
        };
        let file_type = if bm.groups.is_empty() {
            bm.mime_type.clone()
        } else {
            bm.groups.join(", ")
        };
        let icon = icon_theme.icon_for_file(path, is_dir);
        entries.push(FileEntry {
            name: bm.title.clone().into(),
            path: path.to_string_lossy().into_owned().into(),
            is_dir,
            size: if is_dir { String::new() } else { format_size(len) }.into(),
            size_bytes: len as i32,
            date_modified: date_str.into(),
            date_timestamp: date_secs as i32,
            file_type: file_type.into(),
            is_hidden: false,
            is_cut: false,
            is_copied: false,
            selected: false,
            icon,
        });
        filtered.push(bm);
    }

    *recent_items.borrow_mut() = filtered;
    spawn_thumbnail_loader(ui, &entries, thumb_gen);
    ui.set_files(ModelRc::new(VecModel::from(entries)));
    sync_clipboard_markers(ui, clipboard);
    ui.set_browse_state(BrowseState::Recent);
    ui.set_selected_index(-1);
    ui.set_selected_count(0);
    ui.set_current_path(SharedString::from(""));
    update_details_for_selection(ui, folder_calc_gen, icon_theme);
    update_nav_buttons(ui);
}

#[allow(clippy::too_many_arguments)]
fn apply_nav_target(
    ui: &AppWindow,
    target: &NavTarget,
    show_hidden: bool,
    trash_items: &Rc<RefCell<Vec<trash::TrashItem>>>,
    recent_items: &Rc<RefCell<Vec<recent::RecentBookmark>>>,
    folder_calc_gen: &Arc<AtomicU64>,
    thumb_gen: &Arc<AtomicU64>,
    icon_theme: &IconTheme,
    clipboard: &ClipboardState,
) {
    match target {
        NavTarget::Home => apply_home(ui, folder_calc_gen, thumb_gen, icon_theme),
        NavTarget::Directory(path) => apply_directory(
            ui,
            path,
            show_hidden,
            folder_calc_gen,
            thumb_gen,
            icon_theme,
            clipboard,
        ),
        NavTarget::Trash => apply_trash(ui, trash_items, folder_calc_gen, thumb_gen, icon_theme),
        NavTarget::Recent => apply_recent(
            ui,
            recent_items,
            folder_calc_gen,
            thumb_gen,
            icon_theme,
            clipboard,
        ),
    }
}

fn select_paths_in_ui(
    ui: &AppWindow,
    targets: &[PathBuf],
    folder_calc_gen: &Arc<AtomicU64>,
    icon_theme: &IconTheme,
) {
    if targets.is_empty() {
        return;
    }
    let files = ui.get_files();
    let Some(vec_model) = files.as_any().downcast_ref::<VecModel<FileEntry>>() else {
        return;
    };
    let mut first_idx = -1i32;
    for i in 0..vec_model.row_count() {
        if let Some(mut row) = vec_model.row_data(i) {
            let matched = targets.iter().any(|target| {
                Path::new(row.path.as_str()) == target.as_path()
                    || target
                        .file_name()
                        .map(|n| n.to_string_lossy())
                        .as_deref()
                        == Some(row.name.as_str())
            });
            if row.selected != matched {
                row.selected = matched;
                vec_model.set_row_data(i, row);
            }
            if matched && first_idx < 0 {
                first_idx = i as i32;
            }
        }
    }
    if first_idx >= 0 {
        ui.set_selected_index(first_idx);
        sync_selected_count(ui);
        update_details_for_selection(ui, folder_calc_gen, icon_theme);
    }
}

fn open_directory_in_ui(
    ui: &AppWindow,
    tab_mgr: &Rc<RefCell<TabManager>>,
    dir: &Path,
    new_tab: bool,
    show_hidden: bool,
    trash_items: &Rc<RefCell<Vec<trash::TrashItem>>>,
    recent_items: &Rc<RefCell<Vec<recent::RecentBookmark>>>,
    folder_calc_gen: &Arc<AtomicU64>,
    thumb_gen: &Arc<AtomicU64>,
    icon_theme: &IconTheme,
    clipboard: &ClipboardState,
) {
    let resolved = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let target = NavTarget::Directory(resolved);
    let mut mgr = tab_mgr.borrow_mut();
    if new_tab && ui.get_tabs_enabled() {
        mgr.open_new_tab(target.clone());
    } else {
        mgr.push(target.clone());
    }
    ui.set_selected_recent_group("".into());
    mgr.sync_ui(ui);
    drop(mgr);
    apply_nav_target(
        ui,
        &target,
        show_hidden,
        trash_items,
        recent_items,
        folder_calc_gen,
        thumb_gen,
        icon_theme,
        clipboard,
    );
}

fn parse_cli_args() -> (bool, Vec<PathBuf>) {
    let mut new_window = false;
    let mut paths = Vec::new();
    for arg in env::args().skip(1) {
        if arg == "--new-window" {
            new_window = true;
        } else if !arg.starts_with('-') {
            if let Some(p) = dbus_service::uri_or_path_to_pathbuf(&arg) {
                paths.push(p);
            }
        }
    }
    (new_window, paths)
}

#[derive(Clone)]
struct UiContext {
    tab_mgr: Rc<RefCell<TabManager>>,
    show_hidden: Rc<RefCell<bool>>,
    trash_items: Rc<RefCell<Vec<trash::TrashItem>>>,
    recent_items: Rc<RefCell<Vec<recent::RecentBookmark>>>,
    folder_calc_gen: Arc<AtomicU64>,
    thumb_gen: Arc<AtomicU64>,
    icon_theme: Rc<IconTheme>,
    clipboard: Rc<RefCell<ClipboardState>>,
}

thread_local! {
    static UI_CTX: RefCell<Option<UiContext>> = const { RefCell::new(None) };
}

fn handle_notification_action(
    ui: &AppWindow,
    action: notifications::NotificationAction,
    ctx: &UiContext,
) {
    let show_hidden = *ctx.show_hidden.borrow();
    let clipboard = ctx.clipboard.borrow();
    match action {
        notifications::NotificationAction::OpenFolder(dir) => {
            open_directory_in_ui(
                ui,
                &ctx.tab_mgr,
                &dir,
                false,
                show_hidden,
                &ctx.trash_items,
                &ctx.recent_items,
                &ctx.folder_calc_gen,
                &ctx.thumb_gen,
                &ctx.icon_theme,
                &clipboard,
            );
            let _ = ui.show();
        }
        notifications::NotificationAction::UndoTrash(paths) => {
            let mut items = trash::list_trash();
            items.sort_by(|a, b| b.deletion_timestamp.cmp(&a.deletion_timestamp));
            let mut restored_any = false;
            for orig in &paths {
                if let Some(pos) = items.iter().position(|item| &item.original_path == orig) {
                    let item = items.remove(pos);
                    match trash::restore_item(&item) {
                        Ok(_) => restored_any = true,
                        Err(err) => eprintln!("folder-lab: undo trash error: {err}"),
                    }
                }
            }
            if restored_any {
                refresh_trash_count(ui);
                let current_target = ctx.tab_mgr.borrow().current().nav.current().clone();
                if matches!(current_target, NavTarget::Trash | NavTarget::Directory(_)) {
                    apply_nav_target(
                        ui,
                        &current_target,
                        show_hidden,
                        &ctx.trash_items,
                        &ctx.recent_items,
                        &ctx.folder_calc_gen,
                        &ctx.thumb_gen,
                        &ctx.icon_theme,
                        &clipboard,
                    );
                }
                let _ = ui.show();
            }
        }
    }
}

fn handle_dbus_command(
    ui: &AppWindow,
    cmd: dbus_service::DbusCommand,
    ctx: &UiContext,
) {
    let show_hidden = *ctx.show_hidden.borrow();
    let clipboard = ctx.clipboard.borrow();
    match cmd {
        dbus_service::DbusCommand::Activate => {
            let _ = ui.show();
        }
        dbus_service::DbusCommand::NewWindow => {
            if let Err(err) = xdg::open_new_window(None) {
                eprintln!("folder-lab: {err}");
            }
        }
        dbus_service::DbusCommand::OpenPaths(paths) => {
            for (idx, path) in paths.iter().enumerate() {
                let open_in_new_tab = ui.get_tabs_enabled() || idx > 0;
                if path.is_dir() {
                    open_directory_in_ui(
                        ui,
                        &ctx.tab_mgr,
                        path,
                        open_in_new_tab,
                        show_hidden,
                        &ctx.trash_items,
                        &ctx.recent_items,
                        &ctx.folder_calc_gen,
                        &ctx.thumb_gen,
                        &ctx.icon_theme,
                        &clipboard,
                    );
                } else if let Some(parent) = path.parent() {
                    open_directory_in_ui(
                        ui,
                        &ctx.tab_mgr,
                        parent,
                        open_in_new_tab,
                        show_hidden,
                        &ctx.trash_items,
                        &ctx.recent_items,
                        &ctx.folder_calc_gen,
                        &ctx.thumb_gen,
                        &ctx.icon_theme,
                        &clipboard,
                    );
                    select_paths_in_ui(
                        ui,
                        std::slice::from_ref(path),
                        &ctx.folder_calc_gen,
                        &ctx.icon_theme,
                    );
                }
            }
            let _ = ui.show();
        }
        dbus_service::DbusCommand::ShowFolders(paths) => {
            for (idx, path) in paths.iter().enumerate() {
                let dir = if path.is_dir() {
                    path.as_path()
                } else {
                    path.parent().unwrap_or_else(|| Path::new("/"))
                };
                open_directory_in_ui(
                    ui,
                    &ctx.tab_mgr,
                    dir,
                    ui.get_tabs_enabled() || idx > 0,
                    show_hidden,
                    &ctx.trash_items,
                    &ctx.recent_items,
                    &ctx.folder_calc_gen,
                    &ctx.thumb_gen,
                    &ctx.icon_theme,
                    &clipboard,
                );
            }
            let _ = ui.show();
        }
        dbus_service::DbusCommand::ShowItems(paths) => {
            if let Some(first) = paths.first() {
                let dir = first.parent().unwrap_or_else(|| Path::new("/"));
                open_directory_in_ui(
                    ui,
                    &ctx.tab_mgr,
                    dir,
                    ui.get_tabs_enabled(),
                    show_hidden,
                    &ctx.trash_items,
                    &ctx.recent_items,
                    &ctx.folder_calc_gen,
                    &ctx.thumb_gen,
                    &ctx.icon_theme,
                    &clipboard,
                );
                select_paths_in_ui(ui, &paths, &ctx.folder_calc_gen, &ctx.icon_theme);
            }
            let _ = ui.show();
        }
        dbus_service::DbusCommand::ShowItemProperties(paths) => {
            if let Some(first) = paths.first() {
                let dir = first.parent().unwrap_or(first.as_path());
                open_directory_in_ui(
                    ui,
                    &ctx.tab_mgr,
                    dir,
                    ui.get_tabs_enabled(),
                    show_hidden,
                    &ctx.trash_items,
                    &ctx.recent_items,
                    &ctx.folder_calc_gen,
                    &ctx.thumb_gen,
                    &ctx.icon_theme,
                    &clipboard,
                );
                if first.parent().is_some() {
                    select_paths_in_ui(
                        ui,
                        std::slice::from_ref(first),
                        &ctx.folder_calc_gen,
                        &ctx.icon_theme,
                    );
                }
                ui.invoke_open_properties();
            }
            let _ = ui.show();
        }
    }
}

fn update_nav_buttons(ui: &AppWindow) {
    let path_str = ui.get_current_path().to_string();
    let can_up = !path_str.is_empty() && {
        let p = PathBuf::from(&path_str);
        p.parent().is_some()
    };
    ui.set_can_go_up(can_up);
}

fn update_details_for_selection(
    ui: &AppWindow,
    folder_calc_gen: &Arc<AtomicU64>,
    icon_theme: &IconTheme,
) {
    folder_calc_gen.fetch_add(1, Ordering::SeqCst);

    let sel = ui.get_selected_index();
    if sel < 0 {
        ui.set_selected_details(empty_file_details());
        return;
    }

    match ui.get_browse_state() {
        BrowseState::Home => {
            let disks = ui.get_disks();
            if let Some(disk) = disks.row_data(sel as usize) {
                let details = get_disk_details(&disk);
                ui.set_selected_details(details);
            } else {
                ui.set_selected_details(empty_file_details());
            }
        }
        BrowseState::Directory | BrowseState::Trash | BrowseState::Recent => {
            let files = ui.get_files();
            if let Some(entry) = files.row_data(sel as usize) {
                let item_path = if !entry.path.is_empty() {
                    PathBuf::from(entry.path.as_str())
                } else {
                    let current_str = ui.get_current_path().to_string();
                    if current_str.is_empty() {
                        PathBuf::from(entry.name.to_string())
                    } else {
                        PathBuf::from(&current_str).join(entry.name.to_string())
                    }
                };
                let details = get_file_details(&item_path, icon_theme);
                let is_dir = details.is_dir;
                ui.set_selected_details(details);

                if is_dir {
                    item_details::update_details(ui, folder_calc_gen, item_path, sel);
                }
            } else {
                ui.set_selected_details(empty_file_details());
            }
        }
        _ => {
            ui.set_selected_details(empty_file_details());
        }
    }
}

/// Loads `icon_name` (a theme icon name or an absolute image path) and applies
/// it to the item shown in the properties dialog and to its row in the
/// listing. Folder icons are remembered in `.directory` (Desktop Entry
/// format). Returns false when the icon cannot be loaded.
fn apply_item_icon(ui: &AppWindow, icon_theme: &IconTheme, icon_name: &str) -> bool {
    if icon_name.is_empty() {
        return false;
    }
    let icon = if icon_name.starts_with('/') {
        slint::Image::load_from_path(Path::new(icon_name)).ok()
    } else {
        icon_theme.load_icon(icon_name, 64)
    };
    let Some(icon) = icon else { return false };

    let mut props = ui.get_properties_data();
    props.icon_name = icon_name.into();
    props.icon = icon.clone();
    let path = PathBuf::from(props.path.as_str());
    let is_dir = props.is_dir;
    ui.set_properties_data(props);

    // Update the row in the current listing so the new icon shows at once.
    let files = ui.get_files();
    if let Some(model) = files.as_any().downcast_ref::<VecModel<FileEntry>>() {
        for i in 0..model.row_count() {
            if let Some(mut row) = model.row_data(i) {
                if Path::new(row.path.as_str()) == path {
                    row.icon = icon.clone();
                    model.set_row_data(i, row);
                    break;
                }
            }
        }
    }

    // Keep the details pane in sync with the new icon too.
    let selected = ui.get_selected_index();
    if selected >= 0 {
        if let Some(row) = ui.get_files().row_data(selected as usize) {
            if Path::new(row.path.as_str()) == path {
                let mut details = ui.get_selected_details();
                if details.has_selection && !details.is_disk {
                    details.icon = icon.clone();
                    ui.set_selected_details(details);
                }
            }
        }
    }

    // Folders remember their icon in `.directory`, the XDG way.
    if is_dir {
        if let Err(err) = xdg::set_folder_icon(&path, Some(icon_name)) {
            eprintln!("folder-lab: could not save folder icon: {err}");
        }
    }
    true
}

/// Loads the icons matching `search` from the cached category list and
/// pushes them to the icon chooser. Loading is capped so huge themes stay
/// responsive.
fn refresh_icon_picker(
    ui: &AppWindow,
    icon_theme: &IconTheme,
    search: &str,
    names: &Rc<RefCell<Vec<String>>>,
) {
    let needle = search.to_lowercase();
    let names = names.borrow();
    let choices: Vec<IconChoice> = names
        .iter()
        .filter(|name| needle.is_empty() || name.to_lowercase().contains(&needle))
        .take(400)
        .filter_map(|name| {
            icon_theme.load_icon(name, 32).map(|icon| IconChoice {
                name: name.as_str().into(),
                icon,
            })
        })
        .collect();
    ui.set_icon_picker_icons(ModelRc::new(VecModel::from(choices)));
}

fn resolve_special_path(kind: &str) -> PathBuf {
    match kind {
        "desktop" | "downloads" | "documents" | "pictures" | "music" | "videos" => {
            xdg::user_dir(kind)
        }
        _ => xdg::home_dir().unwrap_or_else(|| PathBuf::from("/home")),
    }
}

/// Loads a desktop entry's icon: an absolute path when the entry uses one,
/// otherwise a name looked up in the icon theme.
fn app_icon(icon_theme: &IconTheme, icon_name: &str) -> slint::Image {
    if icon_name.starts_with('/') {
        return slint::Image::load_from_path(Path::new(icon_name)).unwrap_or_default();
    }
    if !icon_name.is_empty() {
        if let Some(image) = icon_theme.load_icon(icon_name, 48) {
            return image;
        }
    }
    icon_theme
        .load_icon("application-x-executable", 48)
        .or_else(|| icon_theme.load_icon("folder", 48))
        .unwrap_or_default()
}

/// Fills the "Open with" chooser for `path`: MIME label, compatible apps (or
/// all installed apps) and the default selection.
fn fill_open_with(
    ui: &AppWindow,
    path: &Path,
    show_all: bool,
    icon_theme: &IconTheme,
    all_apps: &Rc<RefCell<Vec<AppChoice>>>,
) {
    let mime = xdg::mime_for_path(path);
    let matches = xdg::app_choices(&mime);

    let default_id = matches
        .iter()
        .find(|m| m.is_default)
        .or_else(|| matches.iter().find(|m| m.is_compatible))
        .map(|m| m.app.id.clone())
        .unwrap_or_default();

    let choices: Vec<AppChoice> = matches
        .iter()
        .filter(|m| show_all || m.is_compatible)
        .map(|m| AppChoice {
            id: m.app.id.clone().into(),
            name: m.app.name.clone().into(),
            // Loading hundreds of real icons just for the "show all" list
            // would stall the chooser; handlers keep their real icon.
            icon: if show_all && !m.is_compatible {
                app_icon(icon_theme, "")
            } else {
                app_icon(icon_theme, &m.app.icon)
            },
            is_default: m.is_default,
        })
        .collect();

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    ui.set_open_with_file(file_name.into());
    ui.set_open_with_mime(xdg::mime_description(&mime).into());
    *all_apps.borrow_mut() = choices;
    ui.set_open_with_selected(default_id.into());
    ui.set_open_with_show_all(show_all);
    let search = ui.get_open_with_search().to_string();
    filter_open_with_apps(ui, all_apps, &search);
}

/// Shows only the applications whose name or desktop id matches `search`.
fn filter_open_with_apps(ui: &AppWindow, all_apps: &Rc<RefCell<Vec<AppChoice>>>, search: &str) {
    let needle = search.trim().to_lowercase();
    let filtered: Vec<AppChoice> = all_apps
        .borrow()
        .iter()
        .filter(|app| {
            needle.is_empty()
                || app.name.to_lowercase().contains(&needle)
                || app.id.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect();
    ui.set_open_with_apps(ModelRc::new(VecModel::from(filtered)));
}

fn main() -> Result<(), slint::PlatformError> {
    let (new_window, cli_paths) = parse_cli_args();
    if !new_window && dbus_service::try_forward_to_running_instance(&cli_paths) {
        return Ok(());
    }

    let ui = AppWindow::new()?;
    let icon_theme = Rc::new(IconTheme::new());

    ui.set_disks(ModelRc::new(VecModel::from(collect_disks(&icon_theme))));
    ui.set_files(ModelRc::new(VecModel::from(vec![])));
    ui.set_browse_state(BrowseState::Home);
    ui.set_view_mode(ViewMode::MediumIcons);
    ui.set_icon_size(48.0);
    ui.set_list_size(16.0);
    ui.set_sort_field(SortField::Name);
    ui.set_sort_order(SortOrder::Ascending);
    ui.set_show_details(true);
    ui.set_show_hidden(false);

    // Restore the theme, custom colours, view mode and icon size
    let saved = Config::load();
    let theme = ui.global::<Theme>();
    theme.set_preference(saved.theme.into());
    theme.set_custom_bg_hex(saved.custom.bg.as_str().into());
    theme.set_custom_sidebar_hex(saved.custom.sidebar.as_str().into());
    theme.set_custom_ribbon_hex(saved.custom.ribbon.as_str().into());
    theme.set_custom_field_hex(saved.custom.field.as_str().into());
    theme.set_custom_accent_hex(saved.custom.accent.as_str().into());
    theme.set_custom_text_hex(saved.custom.text.as_str().into());
    theme.set_custom_text_secondary_hex(saved.custom.text_secondary.as_str().into());
    theme.set_custom_border_hex(saved.custom.border.as_str().into());
    theme.set_custom_icon_tint_hex(saved.custom.icon_tint.as_str().into());
    apply_custom_hexes(&ui);

    // Keep the saved mode and size consistent: an icon mode must agree with
    // its 16..256px size bucket, otherwise fall back to that mode's default.
    let saved_mode = view_mode_from_key(&saved.view_mode).unwrap_or(ViewMode::MediumIcons);
    let mut saved_size = saved.icon_size.clamp(16, 256);
    if is_icon_view_mode(saved_mode) && view_mode_for_icon_size(saved_size) != saved_mode {
        saved_size = default_icon_size_for(saved_mode);
    }
    ui.set_view_mode(saved_mode);
    ui.set_icon_size(saved_size as f32);
    ui.set_list_size(saved.list_size.clamp(12, 48) as f32);
    ui.set_tabs_enabled(saved.tabs_enabled);
    ui.set_thumbnails_enabled(saved.thumbnails_enabled);
    ui.set_sidebar_drives_enabled(saved.sidebar_drives_enabled);
    ui.set_import_kde_pins(saved.import_kde_pins);
    ui.set_import_gnome_pins(saved.import_gnome_pins);
    sync_sidebar_pins(&ui, &saved.pinned_folders);
    refresh_trash_count(&ui);

    // ── CLI Argument & Initial Navigation Target ─────────────────────────────
    let (initial_target, initial_select_paths) = if let Some(path) = cli_paths.first() {
        if path.is_dir() {
            let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
            (NavTarget::Directory(canonical), Vec::new())
        } else if let Some(parent) = path.parent() {
            let canonical_parent = parent.canonicalize().unwrap_or_else(|_| parent.to_path_buf());
            (NavTarget::Directory(canonical_parent), vec![path.clone()])
        } else {
            (NavTarget::Home, Vec::new())
        }
    } else {
        (NavTarget::Home, Vec::new())
    };

    let show_hidden = Rc::new(RefCell::new(false));
    let clipboard = Rc::new(RefCell::new(ClipboardState::default()));
    let sys_clipboard: Rc<RefCell<Option<arboard::Clipboard>>> = Rc::new(RefCell::new(arboard::Clipboard::new().ok()));
    let pinned_paths = Rc::new(RefCell::new(saved.pinned_folders.clone()));
    let pending_confirm: Rc<RefCell<Option<PendingConfirm>>> = Rc::new(RefCell::new(None));
    let rename_target: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let properties_target: Rc<RefCell<Option<(PathBuf, u32)>>> = Rc::new(RefCell::new(None));
    let tab_mgr = Rc::new(RefCell::new(TabManager::new(initial_target.clone())));
    let trash_items: Rc<RefCell<Vec<trash::TrashItem>>> = Rc::new(RefCell::new(Vec::new()));
    let recent_items: Rc<RefCell<Vec<recent::RecentBookmark>>> = Rc::new(RefCell::new(Vec::new()));
    let folder_calc_gen = Arc::new(AtomicU64::new(0));
    let properties_calc_gen = Arc::new(AtomicU64::new(0));
    let thumb_gen = Arc::new(AtomicU64::new(0));

    // Apply the initial target to the UI
    apply_nav_target(
        &ui,
        &initial_target,
        *show_hidden.borrow(),
        &trash_items,
        &recent_items,
        &folder_calc_gen,
        &thumb_gen,
        &icon_theme,
        &clipboard.borrow(),
    );
    tab_mgr.borrow().sync_ui(&ui);
    if !initial_select_paths.is_empty() {
        select_paths_in_ui(&ui, &initial_select_paths, &folder_calc_gen, &icon_theme);
    }

    // ── Desktop Notifications & D-Bus Activation / FileManager1 Services ───
    UI_CTX.with(|cell| {
        *cell.borrow_mut() = Some(UiContext {
            tab_mgr: tab_mgr.clone(),
            show_hidden: show_hidden.clone(),
            trash_items: trash_items.clone(),
            recent_items: recent_items.clone(),
            folder_calc_gen: folder_calc_gen.clone(),
            thumb_gen: thumb_gen.clone(),
            icon_theme: icon_theme.clone(),
            clipboard: clipboard.clone(),
        });
    });

    let ui_weak_notif = ui.as_weak();
    let notifier = Rc::new(notifications::Notifier::start(move |action| {
        let _ = ui_weak_notif.upgrade_in_event_loop(move |ui| {
            let ctx = UI_CTX.with(|cell| cell.borrow().clone());
            if let Some(ctx) = ctx {
                handle_notification_action(&ui, action, &ctx);
            }
        });
    }));

    let ui_weak_dbus = ui.as_weak();
    dbus_service::start_dbus_services(move |cmd| {
        let _ = ui_weak_dbus.upgrade_in_event_loop(move |ui| {
            let ctx = UI_CTX.with(|cell| cell.borrow().clone());
            if let Some(ctx) = ctx {
                handle_dbus_command(&ui, cmd, &ctx);
            }
        });
    });

    // ── selection-changed & multi-selection ──────────────────────────────────
    let ui_weak = ui.as_weak();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    let tab_clone = tab_mgr.clone();
    ui.on_selection_changed(move |sel| {
        let Some(ui) = ui_weak.upgrade() else { return };
        tab_clone.borrow_mut().current_mut().selected_index = sel;
        sync_selected_count(&ui);
        update_details_for_selection(&ui, &folder_calc_gen_clone, &icon_theme_clone);
    });

    let selection_anchor: Rc<RefCell<Option<usize>>> = Rc::new(RefCell::new(None));

    let ui_weak = ui.as_weak();
    let anchor_clone = selection_anchor.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_item_clicked(move |idx, ctrl, shift| {
        let Some(ui) = ui_weak.upgrade() else { return };
        if idx < 0 {
            return;
        }
        let idx_u = idx as usize;
        let files = ui.get_files();
        let Some(vec_model) = files.as_any().downcast_ref::<VecModel<FileEntry>>() else {
            return;
        };
        let count = vec_model.row_count();
        if idx_u >= count {
            return;
        }

        if shift {
            let anchor = anchor_clone
                .borrow()
                .unwrap_or_else(|| ui.get_selected_index().max(0) as usize)
                .min(count.saturating_sub(1));
            let lo = anchor.min(idx_u);
            let hi = anchor.max(idx_u);
            for i in 0..count {
                if let Some(mut row) = vec_model.row_data(i) {
                    let want = i >= lo && i <= hi;
                    if row.selected != want {
                        row.selected = want;
                        vec_model.set_row_data(i, row);
                    }
                }
            }
            ui.set_selected_index(idx);
        } else if ctrl {
            // Preserve a previously selected single item if its row flag wasn't set yet.
            let prev = ui.get_selected_index();
            if prev >= 0 && (prev as usize) < count {
                if let Some(mut prev_row) = vec_model.row_data(prev as usize) {
                    if !prev_row.selected {
                        let any_sel = (0..count).any(|i| vec_model.row_data(i).is_some_and(|r| r.selected));
                        if !any_sel {
                            prev_row.selected = true;
                            vec_model.set_row_data(prev as usize, prev_row);
                        }
                    }
                }
            }
            if let Some(mut row) = vec_model.row_data(idx_u) {
                row.selected = !row.selected;
                let now_sel = row.selected;
                vec_model.set_row_data(idx_u, row);
                if now_sel {
                    ui.set_selected_index(idx);
                    *anchor_clone.borrow_mut() = Some(idx_u);
                } else {
                    let fallback = (0..count)
                        .find(|&i| vec_model.row_data(i).is_some_and(|r| r.selected))
                        .map(|i| i as i32)
                        .unwrap_or(-1);
                    ui.set_selected_index(fallback);
                }
            }
        } else {
            select_single_item(&ui, idx);
            *anchor_clone.borrow_mut() = Some(idx_u);
        }

        sync_selected_count(&ui);
        update_details_for_selection(&ui, &folder_calc_gen_clone, &icon_theme_clone);
    });

    let ui_weak = ui.as_weak();
    let anchor_clone = selection_anchor.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_item_right_clicked(move |idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        if idx < 0 {
            return;
        }
        let idx_u = idx as usize;
        let already_selected = ui
            .get_files()
            .row_data(idx_u)
            .is_some_and(|r| r.selected);
        if already_selected {
            ui.set_selected_index(idx);
            sync_selected_count(&ui);
            update_details_for_selection(&ui, &folder_calc_gen_clone, &icon_theme_clone);
        } else {
            select_single_item(&ui, idx);
            *anchor_clone.borrow_mut() = Some(idx_u);
        }
    });

    let ui_weak = ui.as_weak();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_select_all(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let state = ui.get_browse_state();
        if state != BrowseState::Directory && state != BrowseState::Trash && state != BrowseState::Recent {
            return;
        }
        let files = ui.get_files();
        let Some(vec_model) = files.as_any().downcast_ref::<VecModel<FileEntry>>() else {
            return;
        };
        let count = vec_model.row_count();
        if count == 0 {
            return;
        }
        for i in 0..count {
            if let Some(mut row) = vec_model.row_data(i) {
                if !row.selected {
                    row.selected = true;
                    vec_model.set_row_data(i, row);
                }
            }
        }
        if ui.get_selected_index() < 0 {
            ui.set_selected_index(0);
        }
        sync_selected_count(&ui);
        update_details_for_selection(&ui, &folder_calc_gen_clone, &icon_theme_clone);
    });

    let ui_weak = ui.as_weak();
    let anchor_clone = selection_anchor.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_clear_selection(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        *anchor_clone.borrow_mut() = None;
        clear_all_selection(&ui);
        update_details_for_selection(&ui, &folder_calc_gen_clone, &icon_theme_clone);
    });

    // ── navigate-to ──────────────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_navigate_to(move |raw_path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let raw = raw_path.to_string();

        let target: PathBuf = if raw.starts_with('/') {
            PathBuf::from(&raw)
        } else {
            let current_str = ui.get_current_path().to_string();
            if current_str.is_empty() {
                return;
            }
            PathBuf::from(&current_str).join(&raw)
        };

        let resolved = target.canonicalize().unwrap_or(target);

        let mut mgr = tab_clone.borrow_mut();
        mgr.push(NavTarget::Directory(resolved.clone()));
        mgr.sync_ui(&ui);
        drop(mgr);

        apply_directory(
            &ui,
            &resolved,
            *show_hidden_clone.borrow(),
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
    });

    // ── navigate-special (Desktop, Downloads, etc.) ──────────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_navigate_special(move |kind| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let target = resolve_special_path(&kind);
        let resolved = target.canonicalize().unwrap_or(target);

        let mut mgr = tab_clone.borrow_mut();
        mgr.push(NavTarget::Directory(resolved.clone()));
        mgr.sync_ui(&ui);
        drop(mgr);

        apply_directory(
            &ui,
            &resolved,
            *show_hidden_clone.borrow(),
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
    });

    // ── navigate-home (This PC) ──────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_navigate_home(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut mgr = tab_clone.borrow_mut();
        mgr.push(NavTarget::Home);
        mgr.sync_ui(&ui);
        drop(mgr);
        apply_home(&ui, &folder_calc_gen_clone, &thumb_gen_clone, &icon_theme_clone);
    });

    // ── navigate-recent ──────────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_navigate_recent(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut mgr = tab_clone.borrow_mut();
        mgr.push(NavTarget::Recent);
        mgr.sync_ui(&ui);
        drop(mgr);
        apply_recent(
            &ui,
            &recent_clone,
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
    });

    // ── navigate-trash ───────────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let trash_clone = trash_items.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_navigate_trash(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut mgr = tab_clone.borrow_mut();
        mgr.push(NavTarget::Trash);
        mgr.sync_ui(&ui);
        drop(mgr);
        apply_trash(&ui, &trash_clone, &folder_calc_gen_clone, &thumb_gen_clone, &icon_theme_clone);
    });

    // ── navigate-up ───────────────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_navigate_up(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let current_str = ui.get_current_path().to_string();
        if current_str.is_empty() {
            return;
        }
        let current = PathBuf::from(&current_str);
        if let Some(parent) = current.parent() {
            let parent = parent.to_path_buf();
            if parent.as_os_str().is_empty() {
                let mut mgr = tab_clone.borrow_mut();
                mgr.push(NavTarget::Home);
                mgr.sync_ui(&ui);
                drop(mgr);
                apply_home(&ui, &folder_calc_gen_clone, &thumb_gen_clone, &icon_theme_clone);
            } else {
                let mut mgr = tab_clone.borrow_mut();
                mgr.push(NavTarget::Directory(parent.clone()));
                mgr.sync_ui(&ui);
                drop(mgr);
                apply_directory(
                    &ui,
                    &parent,
                    *show_hidden_clone.borrow(),
                    &folder_calc_gen_clone,
                    &thumb_gen_clone,
                    &icon_theme_clone,
                    &clip_clone.borrow(),
                );
            }
        } else {
            let mut mgr = tab_clone.borrow_mut();
            mgr.push(NavTarget::Home);
            mgr.sync_ui(&ui);
            drop(mgr);
            apply_home(&ui, &folder_calc_gen_clone, &thumb_gen_clone, &icon_theme_clone);
        }
    });

    // ── navigate-back ─────────────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let trash_clone = trash_items.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_navigate_back(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut mgr = tab_clone.borrow_mut();
        if let Some(target) = mgr.go_back() {
            mgr.sync_ui(&ui);
            drop(mgr);
            apply_nav_target(
                &ui,
                &target,
                *show_hidden_clone.borrow(),
                &trash_clone,
                &recent_clone,
                &folder_calc_gen_clone,
                &thumb_gen_clone,
                &icon_theme_clone,
                &clip_clone.borrow(),
            );
        }
    });

    // ── navigate-forward ──────────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let trash_clone = trash_items.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_navigate_forward(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut mgr = tab_clone.borrow_mut();
        if let Some(target) = mgr.go_forward() {
            mgr.sync_ui(&ui);
            drop(mgr);
            apply_nav_target(
                &ui,
                &target,
                *show_hidden_clone.borrow(),
                &trash_clone,
                &recent_clone,
                &folder_calc_gen_clone,
                &thumb_gen_clone,
                &icon_theme_clone,
                &clip_clone.borrow(),
            );
        }
    });

    // ── refresh ───────────────────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let show_hidden_clone = show_hidden.clone();
    let trash_clone = trash_items.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_refresh(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        match ui.get_browse_state() {
            BrowseState::Home => {
                ui.set_disks(ModelRc::new(VecModel::from(collect_disks(&icon_theme_clone))));
                apply_home(&ui, &folder_calc_gen_clone, &thumb_gen_clone, &icon_theme_clone);
            }
            BrowseState::Trash => {
                apply_trash(&ui, &trash_clone, &folder_calc_gen_clone, &thumb_gen_clone, &icon_theme_clone);
            }
            BrowseState::Recent => {
                apply_recent(
                    &ui,
                    &recent_clone,
                    &folder_calc_gen_clone,
                    &thumb_gen_clone,
                    &icon_theme_clone,
                    &clip_clone.borrow(),
                );
            }
            BrowseState::Directory | BrowseState::Empty | BrowseState::NoPermission => {
                let current_str = ui.get_current_path().to_string();
                if current_str.is_empty() {
                    ui.set_disks(ModelRc::new(VecModel::from(collect_disks(&icon_theme_clone))));
                    apply_home(&ui, &folder_calc_gen_clone, &thumb_gen_clone, &icon_theme_clone);
                } else {
                    let path = PathBuf::from(&current_str);
                    apply_directory(
                        &ui,
                        &path,
                        *show_hidden_clone.borrow(),
                        &folder_calc_gen_clone,
                        &thumb_gen_clone,
                        &icon_theme_clone,
                        &clip_clone.borrow(),
                    );
                }
            }
        }
    });

    // ── key-nav (letter navigation in directory and home) ─────────────────────
    let ui_weak = ui.as_weak();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_key_nav(move |ch| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let ch_str = ch.to_string();
        if ch_str.is_empty() {
            return;
        }

        let query = ch_str.to_lowercase();
        let current_sel = ui.get_selected_index();

        match ui.get_browse_state() {
            BrowseState::Home => {
                let disks = ui.get_disks();
                let count = disks.row_count();
                if count == 0 {
                    return;
                }
                let mut matches = Vec::new();
                for i in 0..count {
                    if let Some(disk) = disks.row_data(i) {
                        let name = disk.title.to_lowercase();
                        if name.starts_with(&query) {
                            matches.push(i as i32);
                        }
                    }
                }
                if matches.is_empty() {
                    return;
                }
                let next_index = if let Some(pos) = matches.iter().position(|&idx| idx == current_sel) {
                    let next_pos = (pos + 1) % matches.len();
                    matches[next_pos]
                } else {
                    matches[0]
                };
                ui.set_selected_index(next_index);
                update_details_for_selection(&ui, &folder_calc_gen_clone, &icon_theme_clone);
            }
            BrowseState::Directory | BrowseState::Trash | BrowseState::Recent => {
                let files = ui.get_files();
                let count = files.row_count();
                if count == 0 {
                    return;
                }
                let mut matches = Vec::new();
                for i in 0..count {
                    if let Some(entry) = files.row_data(i) {
                        let name = entry.name.to_lowercase();
                        if name.starts_with(&query) {
                            matches.push(i as i32);
                        }
                    }
                }
                if matches.is_empty() {
                    return;
                }
                let next_index = if let Some(pos) = matches.iter().position(|&idx| idx == current_sel) {
                    let next_pos = (pos + 1) % matches.len();
                    matches[next_pos]
                } else {
                    matches[0]
                };
                select_single_item(&ui, next_index);
                update_details_for_selection(&ui, &folder_calc_gen_clone, &icon_theme_clone);
            }
            _ => {}
        }
    });

    // ── navigate-arrows ───────────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_navigate_arrows(move |delta| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let count = match ui.get_browse_state() {
            BrowseState::Home => ui.get_disks().row_count() as i32,
            BrowseState::Directory | BrowseState::Trash | BrowseState::Recent => ui.get_files().row_count() as i32,
            _ => 0,
        };
        if count == 0 {
            return;
        }
        let current = ui.get_selected_index();
        let next = if current < 0 {
            0
        } else {
            (current + delta).clamp(0, count - 1)
        };
        if ui.get_browse_state() == BrowseState::Home {
            ui.set_selected_index(next);
            sync_selected_count(&ui);
        } else {
            select_single_item(&ui, next);
        }
        update_details_for_selection(&ui, &folder_calc_gen_clone, &icon_theme_clone);
    });

    // ── activate-selected (Enter key) ─────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_activate_selected(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let sel = ui.get_selected_index();
        if sel < 0 {
            return;
        }

        if ui.get_browse_state() == BrowseState::Home {
            let disks = ui.get_disks();
            if let Some(disk) = disks.row_data(sel as usize) {
                let target = PathBuf::from(disk.mount.to_string());
                let resolved = target.canonicalize().unwrap_or(target);

                let mut mgr = tab_clone.borrow_mut();
                mgr.push(NavTarget::Directory(resolved.clone()));
                mgr.sync_ui(&ui);
                drop(mgr);

                apply_directory(
                    &ui,
                    &resolved,
                    *show_hidden_clone.borrow(),
                    &folder_calc_gen_clone,
                    &thumb_gen_clone,
                    &icon_theme_clone,
                    &clip_clone.borrow(),
                );
            }
            return;
        }

        if ui.get_browse_state() == BrowseState::Directory || ui.get_browse_state() == BrowseState::Recent {
            let files = ui.get_files();
            if let Some(entry) = files.row_data(sel as usize) {
                let path = if !entry.path.is_empty() {
                    PathBuf::from(entry.path.as_str())
                } else {
                    PathBuf::from(ui.get_current_path().to_string()).join(entry.name.to_string())
                };
                if entry.is_dir {
                    let resolved = path.canonicalize().unwrap_or(path);
                    let mut mgr = tab_clone.borrow_mut();
                    mgr.push(NavTarget::Directory(resolved.clone()));
                    mgr.sync_ui(&ui);
                    drop(mgr);

                    apply_directory(
                        &ui,
                        &resolved,
                        *show_hidden_clone.borrow(),
                        &folder_calc_gen_clone,
                        &thumb_gen_clone,
                        &icon_theme_clone,
                        &clip_clone.borrow(),
                    );
                } else {
                    match xdg::open_path(&path) {
                        Ok(()) => {
                            let mime = xdg::mime_for_path(&path);
                            let _ = recent::record_recent_file(&path, &mime, "Folder Lab", "folder-lab %u");
                            if ui.get_browse_state() == BrowseState::Recent {
                                apply_recent(
                                    &ui,
                                    &recent_clone,
                                    &folder_calc_gen_clone,
                                    &thumb_gen_clone,
                                    &icon_theme_clone,
                                    &clip_clone.borrow(),
                                );
                            }
                        }
                        Err(err) => eprintln!("folder-lab: {err}"),
                    }
                }
            }
        }
    });

    // ── Sorting ───────────────────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_sort_changed(move |field, order| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let state = ui.get_browse_state();
        if state != BrowseState::Directory && state != BrowseState::Trash && state != BrowseState::Recent {
            return;
        }
        let files_rc = ui.get_files();
        let mut entries: Vec<FileEntry> = (0..files_rc.row_count())
            .filter_map(|i| files_rc.row_data(i))
            .collect();
        sort_entries(&mut entries, field, order);
        ui.set_files(ModelRc::new(VecModel::from(entries)));
        ui.set_selected_index(-1);
        update_details_for_selection(&ui, &folder_calc_gen_clone, &icon_theme_clone);
    });

    // ── View Mode / icon size changed ─────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let thumb_gen_clone = thumb_gen.clone();
    let prev_thumb_px = Rc::new(RefCell::new(current_display_thumb_px(&ui)));
    ui.on_view_mode_changed(move |_mode| {
        // The UI property already holds the new value. Setting it again here
        // would re-fire `changed view-mode` and spin forever.
        let Some(ui) = ui_weak.upgrade() else { return };
        save_from_ui(&ui);
        let target_px = current_display_thumb_px(&ui);
        let mut prev = prev_thumb_px.borrow_mut();
        if *prev != target_px {
            *prev = target_px;
            let state = ui.get_browse_state();
            if state == BrowseState::Directory || state == BrowseState::Recent {
                let files_rc = ui.get_files();
                let entries: Vec<FileEntry> = (0..files_rc.row_count())
                    .filter_map(|i| files_rc.row_data(i))
                    .collect();
                spawn_thumbnail_loader(&ui, &entries, &thumb_gen_clone);
            }
        }
    });

    let ui_weak = ui.as_weak();
    let thumb_gen_clone = thumb_gen.clone();
    let prev_thumb_px = Rc::new(RefCell::new(current_display_thumb_px(&ui)));
    ui.on_icon_size_changed(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        save_from_ui(&ui);
        let target_px = current_display_thumb_px(&ui);
        let mut prev = prev_thumb_px.borrow_mut();
        if prev.abs_diff(target_px) >= 6 {
            *prev = target_px;
            let state = ui.get_browse_state();
            if state == BrowseState::Directory || state == BrowseState::Recent {
                let files_rc = ui.get_files();
                let entries: Vec<FileEntry> = (0..files_rc.row_count())
                    .filter_map(|i| files_rc.row_data(i))
                    .collect();
                spawn_thumbnail_loader(&ui, &entries, &thumb_gen_clone);
            }
        }
    });

    let ui_weak = ui.as_weak();
    let thumb_gen_clone = thumb_gen.clone();
    let prev_list_thumb_px = Rc::new(RefCell::new(current_display_thumb_px(&ui)));
    ui.on_list_size_changed(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        save_from_ui(&ui);
        let target_px = current_display_thumb_px(&ui);
        let mut prev = prev_list_thumb_px.borrow_mut();
        if prev.abs_diff(target_px) >= 4 {
            *prev = target_px;
            let state = ui.get_browse_state();
            if state == BrowseState::Directory || state == BrowseState::Recent {
                let files_rc = ui.get_files();
                let entries: Vec<FileEntry> = (0..files_rc.row_count())
                    .filter_map(|i| files_rc.row_data(i))
                    .collect();
                spawn_thumbnail_loader(&ui, &entries, &thumb_gen_clone);
            }
        }
    });

    // ── Open files / "Open with" chooser ──────────────────────────────────────
    let resolve_item_path = |ui: &AppWindow, name: &str| -> Option<PathBuf> {
        let sel = ui.get_selected_index();
        if sel >= 0 {
            if let Some(entry) = ui.get_files().row_data(sel as usize) {
                if !entry.path.is_empty() && entry.name.as_str() == name {
                    return Some(PathBuf::from(entry.path.as_str()));
                }
            }
        }
        let current = ui.get_current_path().to_string();
        if current.is_empty() {
            None
        } else {
            Some(PathBuf::from(current).join(name))
        }
    };

    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_open_path(move |name| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(path) = resolve_item_path(&ui, name.as_str()) else { return };
        if path.is_dir() {
            let resolved = path.canonicalize().unwrap_or(path);
            let mut mgr = tab_clone.borrow_mut();
            mgr.push(NavTarget::Directory(resolved.clone()));
            mgr.sync_ui(&ui);
            drop(mgr);
            apply_directory(
                &ui,
                &resolved,
                *show_hidden_clone.borrow(),
                &folder_calc_gen_clone,
                &thumb_gen_clone,
                &icon_theme_clone,
                &clip_clone.borrow(),
            );
            return;
        }
        match xdg::open_path(&path) {
            Ok(()) => {
                let mime = xdg::mime_for_path(&path);
                let _ = recent::record_recent_file(&path, &mime, "Folder Lab", "folder-lab %u");
                if ui.get_browse_state() == BrowseState::Recent {
                    apply_recent(
                        &ui,
                        &recent_clone,
                        &folder_calc_gen_clone,
                        &thumb_gen_clone,
                        &icon_theme_clone,
                        &clip_clone.borrow(),
                    );
                }
            }
            Err(err) => eprintln!("folder-lab: {err}"),
        }
    });

    let open_with_target: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let open_with_all_apps: Rc<RefCell<Vec<AppChoice>>> = Rc::new(RefCell::new(Vec::new()));

    let ui_weak = ui.as_weak();
    let icon_theme_clone = icon_theme.clone();
    let target_clone = open_with_target.clone();
    let all_apps_clone = open_with_all_apps.clone();
    ui.on_open_with(move |name| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(path) = resolve_item_path(&ui, name.as_str()) else { return };
        *target_clone.borrow_mut() = Some(path.clone());
        ui.set_open_with_search("".into());
        fill_open_with(&ui, &path, false, &icon_theme_clone, &all_apps_clone);
        ui.set_open_with_set_default(false);
        ui.set_open_with_visible(true);
    });

    let ui_weak = ui.as_weak();
    let icon_theme_clone = icon_theme.clone();
    let target_clone = open_with_target.clone();
    let all_apps_clone = open_with_all_apps.clone();
    ui.on_show_all_requested(move |show_all| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(path) = target_clone.borrow().clone() else { return };
        let selected = ui.get_open_with_selected().to_string();
        fill_open_with(&ui, &path, show_all, &icon_theme_clone, &all_apps_clone);
        let apps = ui.get_open_with_apps();
        let still_listed = (0..apps.row_count())
            .filter_map(|i| apps.row_data(i))
            .any(|app| app.id == selected.as_str());
        if still_listed {
            ui.set_open_with_selected(selected.into());
        }
    });

    let ui_weak = ui.as_weak();
    let all_apps_clone = open_with_all_apps.clone();
    ui.on_open_with_search_changed(move |text| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_open_with_search(text.clone());
        filter_open_with_apps(&ui, &all_apps_clone, &text);
    });

    let ui_weak = ui.as_weak();
    let target_clone = open_with_target.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_launch_app(move |app_id, set_default| {
        let Some(path) = target_clone.borrow().clone() else { return };
        let app_id = app_id.to_string();
        let Some(app) = xdg::desktop_apps().into_iter().find(|a| a.id == app_id) else {
            return;
        };
        let mime = xdg::mime_for_path(&path);
        if set_default {
            if let Err(err) = xdg::set_default_app(&mime, &app_id) {
                eprintln!("folder-lab: could not set default application: {err}");
            }
        }
        match xdg::launch_app(&app, &path) {
            Ok(()) => {
                if !path.is_dir() {
                    let _ = recent::record_recent_file(&path, &mime, &app.name, &app.exec);
                    if let Some(ui) = ui_weak.upgrade() {
                        if ui.get_browse_state() == BrowseState::Recent {
                            apply_recent(
                                &ui,
                                &recent_clone,
                                &folder_calc_gen_clone,
                                &thumb_gen_clone,
                                &icon_theme_clone,
                                &clip_clone.borrow(),
                            );
                        }
                    }
                }
            }
            Err(err) => eprintln!("folder-lab: {err}"),
        }
    });

    // ── New folder action ─────────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let show_hidden_clone = show_hidden.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_new_folder(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let current_str = ui.get_current_path().to_string();
        if current_str.is_empty() {
            return;
        }
        let base_dir = PathBuf::from(&current_str);
        let mut folder_name = "New folder".to_string();
        let mut counter = 2;
        while base_dir.join(&folder_name).exists() {
            folder_name = format!("New folder ({counter})");
            counter += 1;
        }
        let _ = fs::create_dir(base_dir.join(&folder_name));
        apply_directory(
            &ui,
            &base_dir,
            *show_hidden_clone.borrow(),
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
    });

    // ── Delete (Trash in Directory, Full Delete in Trash, Remove in Recent)
    let ui_weak = ui.as_weak();
    let show_hidden_clone = show_hidden.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    let notifier_clone = notifier.clone();
    ui.on_delete(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let indices = selected_indices(&ui);
        if indices.is_empty() {
            return;
        }
        let files = ui.get_files();
        match ui.get_browse_state() {
            BrowseState::Directory => {
                let current_str = ui.get_current_path().to_string();
                let mut trashed_paths = Vec::new();
                for idx in indices {
                    if let Some(entry) = files.row_data(idx) {
                        let path = entry_path(&ui, &entry);
                        match trash::move_to_trash(&path) {
                            Ok(_) => trashed_paths.push(path),
                            Err(err) => eprintln!("folder-lab: {err}"),
                        }
                    }
                }
                refresh_trash_count(&ui);
                apply_directory(
                    &ui,
                    &PathBuf::from(&current_str),
                    *show_hidden_clone.borrow(),
                    &folder_calc_gen_clone,
                    &thumb_gen_clone,
                    &icon_theme_clone,
                    &clip_clone.borrow(),
                );
                if !trashed_paths.is_empty() {
                    let count = trashed_paths.len();
                    let label = if count == 1 {
                        trashed_paths[0]
                            .file_name()
                            .map(|n| format!("Moved \"{}\" to Trash", n.to_string_lossy()))
                            .unwrap_or_else(|| "Moved 1 item to Trash".into())
                    } else {
                        format!("Moved {count} items to Trash")
                    };
                    notifier_clone.notify(notifications::NotificationRequest {
                        summary: "Moved to Trash".into(),
                        body: label,
                        icon: "user-trash".into(),
                        actions: vec![(
                            "undo",
                            "Undo",
                            notifications::NotificationAction::UndoTrash(trashed_paths),
                        )],
                    });
                }
            }
            BrowseState::Trash => {
                // Inside Trash, deleting an item always means Full Delete (with confirmation).
                ui.invoke_permanent_delete();
            }
            BrowseState::Recent => {
                for idx in indices {
                    if let Some(entry) = files.row_data(idx) {
                        if !entry.path.is_empty() {
                            if let Err(err) = recent::remove_recent_file(entry.path.as_str()) {
                                eprintln!("folder-lab: {err}");
                            }
                        }
                    }
                }
                apply_recent(
                    &ui,
                    &recent_clone,
                    &folder_calc_gen_clone,
                    &thumb_gen_clone,
                    &icon_theme_clone,
                    &clip_clone.borrow(),
                );
            }
            _ => {}
        }
    });

    // ── Permanent Delete (Shift+Delete or Trash "Full delete", with confirmation)
    let ui_weak = ui.as_weak();
    let trash_clone = trash_items.clone();
    let confirm_clone = pending_confirm.clone();
    ui.on_permanent_delete(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let indices = selected_indices(&ui);
        if indices.is_empty() {
            return;
        }
        let files = ui.get_files();
        match ui.get_browse_state() {
            BrowseState::Directory => {
                let paths: Vec<PathBuf> = indices
                    .iter()
                    .filter_map(|&idx| files.row_data(idx))
                    .map(|entry| entry_path(&ui, &entry))
                    .collect();
                if paths.is_empty() {
                    return;
                }
                let msg = if paths.len() == 1 {
                    let name = files.row_data(indices[0]).map(|e| e.name.to_string()).unwrap_or_default();
                    format!("Permanently delete \"{name}\"? This cannot be undone.")
                } else {
                    format!("Permanently delete {} selected items? This cannot be undone.", paths.len())
                };
                *confirm_clone.borrow_mut() = Some(PendingConfirm::PermanentDelete(paths));
                ui.set_confirm_title("Full delete".into());
                ui.set_confirm_message(msg.into());
                ui.set_confirm_button_label("Full delete".into());
                ui.set_confirm_visible(true);
            }
            BrowseState::Trash => {
                let trash_list = trash_clone.borrow();
                let found: Vec<trash::TrashItem> = indices
                    .iter()
                    .filter_map(|&idx| files.row_data(idx))
                    .filter_map(|entry| {
                        let target = PathBuf::from(entry.path.as_str());
                        trash_list.iter().find(|t| t.trashed_file_path == target).cloned()
                    })
                    .collect();
                if found.is_empty() {
                    return;
                }
                let msg = if found.len() == 1 {
                    format!("Permanently delete \"{}\" from Trash? This cannot be undone.", found[0].display_name)
                } else {
                    format!("Permanently delete {} selected items from Trash? This cannot be undone.", found.len())
                };
                *confirm_clone.borrow_mut() = Some(PendingConfirm::PermanentTrashDelete(found));
                ui.set_confirm_title("Full delete".into());
                ui.set_confirm_message(msg.into());
                ui.set_confirm_button_label("Full delete".into());
                ui.set_confirm_visible(true);
            }
            _ => {}
        }
    });

    // ── Trash actions (Undelete / Empty Trash with confirmation) ───────────────
    let ui_weak = ui.as_weak();
    let trash_clone = trash_items.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_restore_selected(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if ui.get_browse_state() != BrowseState::Trash {
            return;
        }
        let indices = selected_indices(&ui);
        if indices.is_empty() {
            return;
        }
        let files = ui.get_files();
        let trash_list = trash_clone.borrow();
        let to_restore: Vec<trash::TrashItem> = indices
            .into_iter()
            .filter_map(|idx| files.row_data(idx))
            .filter_map(|entry| {
                let target = PathBuf::from(entry.path.as_str());
                trash_list.iter().find(|t| t.trashed_file_path == target).cloned()
            })
            .collect();
        drop(trash_list);

        for item in to_restore {
            if let Err(err) = trash::restore_item(&item) {
                eprintln!("folder-lab: {err}");
            }
        }
        apply_trash(&ui, &trash_clone, &folder_calc_gen_clone, &thumb_gen_clone, &icon_theme_clone);
    });

    let ui_weak = ui.as_weak();
    let confirm_clone = pending_confirm.clone();
    ui.on_empty_trash(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if ui.get_files().row_count() == 0 {
            return;
        }
        *confirm_clone.borrow_mut() = Some(PendingConfirm::EmptyTrash);
        ui.set_confirm_title("Empty Trash".into());
        ui.set_confirm_message(
            "Permanently delete all items in Trash? This cannot be undone.".into(),
        );
        ui.set_confirm_button_label("Empty Trash".into());
        ui.set_confirm_visible(true);
    });

    let ui_weak = ui.as_weak();
    let confirm_clone = pending_confirm.clone();
    let show_hidden_clone = show_hidden.clone();
    let trash_clone = trash_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_confirm_accepted(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(action) = confirm_clone.borrow_mut().take() else { return };
        match action {
            PendingConfirm::PermanentDelete(paths) => {
                for path in paths {
                    if let Err(err) = remove_entry(&path) {
                        eprintln!("folder-lab: could not delete {}: {err}", path.display());
                    }
                }
                let current_str = ui.get_current_path().to_string();
                if !current_str.is_empty() {
                    apply_directory(
                        &ui,
                        &PathBuf::from(&current_str),
                        *show_hidden_clone.borrow(),
                        &folder_calc_gen_clone,
                        &thumb_gen_clone,
                        &icon_theme_clone,
                        &clip_clone.borrow(),
                    );
                }
            }
            PendingConfirm::PermanentTrashDelete(items) => {
                for item in items {
                    if let Err(err) = trash::delete_permanently(&item) {
                        eprintln!("folder-lab: {err}");
                    }
                }
                apply_trash(&ui, &trash_clone, &folder_calc_gen_clone, &thumb_gen_clone, &icon_theme_clone);
            }
            PendingConfirm::EmptyTrash => {
                if let Err(err) = trash::empty_trash() {
                    eprintln!("folder-lab: {err}");
                }
                if ui.get_browse_state() == BrowseState::Trash {
                    apply_trash(&ui, &trash_clone, &folder_calc_gen_clone, &thumb_gen_clone, &icon_theme_clone);
                }
            }
        }
    });

    // ── Recent actions (Filter by group / Clear) ─────────────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_recent_group_selected(move |group| {
        let Some(ui) = ui_weak.upgrade() else { return };
        tab_clone.borrow_mut().current_mut().selected_recent_group = group.to_string();
        ui.set_selected_recent_group(group);
        if ui.get_browse_state() == BrowseState::Recent {
            apply_recent(
                &ui,
                &recent_clone,
                &folder_calc_gen_clone,
                &thumb_gen_clone,
                &icon_theme_clone,
                &clip_clone.borrow(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_clear_recent(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let grp = ui.get_selected_recent_group().to_string();
        let filter = (!grp.is_empty()).then_some(grp.as_str());
        if let Err(err) = recent::clear_recent_files(filter) {
            eprintln!("folder-lab: {err}");
        }
        if ui.get_browse_state() == BrowseState::Recent {
            apply_recent(
                &ui,
                &recent_clone,
                &folder_calc_gen_clone,
                &thumb_gen_clone,
                &icon_theme_clone,
                &clip_clone.borrow(),
            );
        }
    });

    // ── Cut / Copy / Paste actions ────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let clip_clone = clipboard.clone();
    ui.on_copy(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let state = ui.get_browse_state();
        if state != BrowseState::Directory && state != BrowseState::Recent {
            return;
        }
        let paths = selected_paths(&ui);
        if paths.is_empty() {
            return;
        }
        let mut clip = clip_clone.borrow_mut();
        clip.paths = paths;
        clip.is_cut = false;
        sync_clipboard_markers(&ui, &clip);
        ui.set_can_paste(true);
    });

    let ui_weak = ui.as_weak();
    let clip_clone = clipboard.clone();
    ui.on_cut(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if ui.get_browse_state() != BrowseState::Directory {
            return;
        }
        let paths = selected_paths(&ui);
        if paths.is_empty() {
            return;
        }
        let mut clip = clip_clone.borrow_mut();
        clip.paths = paths;
        clip.is_cut = true;
        sync_clipboard_markers(&ui, &clip);
        ui.set_can_paste(true);
    });

    let ui_weak = ui.as_weak();
    let clip_clone = clipboard.clone();
    let show_hidden_clone = show_hidden.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    let notifier_clone = notifier.clone();
    ui.on_paste(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let current_str = ui.get_current_path().to_string();
        if current_str.is_empty() {
            return;
        }
        let dest_dir = PathBuf::from(&current_str);

        let mut clip = clip_clone.borrow_mut();
        if clip.paths.is_empty() {
            return;
        }
        let mut pasted_dests: Vec<PathBuf> = Vec::new();
        for src in &clip.paths {
            let Ok(meta) = fs::symlink_metadata(src) else {
                continue;
            };
            let Some(name) = src.file_name() else {
                continue;
            };
            let is_dir = meta.file_type().is_dir();

            if clip.is_cut {
                if src.parent() == Some(dest_dir.as_path()) {
                    pasted_dests.push(src.clone());
                    continue;
                }
                let dest = unique_destination(&dest_dir, name, is_dir, false);
                match move_entry(src, &dest) {
                    Ok(()) => pasted_dests.push(dest),
                    Err(err) => eprintln!("folder-lab: could not move {}: {err}", src.display()),
                }
            } else {
                let dest = unique_destination(&dest_dir, name, is_dir, true);
                match copy_entry(src, &dest) {
                    Ok(()) => pasted_dests.push(dest),
                    Err(err) => eprintln!("folder-lab: could not copy {}: {err}", src.display()),
                }
            }
        }
        let was_cut = clip.is_cut;
        if clip.is_cut {
            clip.paths.clear();
            ui.set_can_paste(false);
        }

        apply_directory(
            &ui,
            &dest_dir,
            *show_hidden_clone.borrow(),
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip,
        );
        drop(clip);

        // Select all pasted items automatically so they are highlighted.
        if !pasted_dests.is_empty() {
            select_paths_in_ui(&ui, &pasted_dests, &folder_calc_gen_clone, &icon_theme_clone);
            let count = pasted_dests.len();
            let verb = if was_cut { "Moved" } else { "Copied" };
            notifier_clone.notify(notifications::NotificationRequest {
                summary: format!("{verb} {count} item{}", if count == 1 { "" } else { "s" }),
                body: format!("Destination: {}", dest_dir.display()),
                icon: "folder-lab".into(),
                actions: vec![(
                    "open",
                    "Open folder",
                    notifications::NotificationAction::OpenFolder(dest_dir.clone()),
                )],
            });
        }
    });

    // ── Rename (F2, CommandBar, ContextMenu) ──────────────────────────────────
    let ui_weak = ui.as_weak();
    let rename_clone = rename_target.clone();
    ui.on_rename(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if ui.get_browse_state() != BrowseState::Directory {
            return;
        }
        let sel = ui.get_selected_index();
        if sel < 0 {
            return;
        }
        if let Some(entry) = ui.get_files().row_data(sel as usize) {
            let path = if !entry.path.is_empty() {
                PathBuf::from(entry.path.as_str())
            } else {
                PathBuf::from(ui.get_current_path().to_string()).join(entry.name.to_string())
            };
            *rename_clone.borrow_mut() = Some(path);
            ui.set_rename_value(entry.name);
            ui.set_rename_visible(true);
        }
    });

    let ui_weak = ui.as_weak();
    let rename_clone = rename_target.clone();
    let show_hidden_clone = show_hidden.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_commit_rename(move |new_name| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(old_path) = rename_clone.borrow_mut().take() else { return };
        let trimmed = new_name.trim();
        if trimmed.is_empty() || trimmed == "." || trimmed == ".." || trimmed.contains('/') {
            return;
        }
        let Some(parent) = old_path.parent() else { return };
        let new_path = parent.join(trimmed);
        if new_path != old_path {
            if let Err(err) = fs::rename(&old_path, &new_path) {
                eprintln!("folder-lab: could not rename {}: {err}", old_path.display());
            }
        }
        let current_str = ui.get_current_path().to_string();
        if !current_str.is_empty() {
            apply_directory(
                &ui,
                &PathBuf::from(&current_str),
                *show_hidden_clone.borrow(),
                &folder_calc_gen_clone,
                &thumb_gen_clone,
                &icon_theme_clone,
                &clip_clone.borrow(),
            );
        }
    });

    // ── Context Menu extras (Archive check, New window, Pin, Terminal, etc.) ─
    let ui_weak = ui.as_weak();
    ui.on_prepare_context_menu(move |name| {
        let Some(ui) = ui_weak.upgrade() else { return };
        if name.is_empty() {
            ui.set_context_menu_is_archive(false);
            return;
        }
        let is_arch = is_archive_path(Path::new(name.as_str()));
        ui.set_context_menu_is_archive(is_arch);
    });

    let ui_weak = ui.as_weak();
    ui.on_open_new_window(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let sel = ui.get_selected_index();
        let target = if sel >= 0 {
            ui.get_files().row_data(sel as usize).and_then(|e| {
                if e.is_dir && !e.path.is_empty() {
                    Some(PathBuf::from(e.path.as_str()))
                } else {
                    None
                }
            })
        } else {
            let cur = ui.get_current_path().to_string();
            (!cur.is_empty()).then(|| PathBuf::from(cur))
        };
        if let Err(err) = xdg::open_new_window(target.as_deref()) {
            eprintln!("folder-lab: {err}");
        }
    });

    let ui_weak = ui.as_weak();
    let pinned_clone = pinned_paths.clone();
    ui.on_pin_to_quick_access(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let sel = ui.get_selected_index();
        let target = if sel >= 0 {
            ui.get_files().row_data(sel as usize).and_then(|e| {
                if e.is_dir && !e.path.is_empty() {
                    Some(PathBuf::from(e.path.as_str()))
                } else {
                    None
                }
            })
        } else {
            let cur = ui.get_current_path().to_string();
            (!cur.is_empty()).then(|| PathBuf::from(cur))
        };
        let Some(path) = target else { return };
        let path_str = path.to_string_lossy().into_owned();
        let mut pins = pinned_clone.borrow_mut();
        if !pins.iter().any(|p| p == &path_str) {
            pins.push(path_str);
            sync_sidebar_pins(&ui, &pins);
            drop(pins);
            save_from_ui(&ui);
        }
    });

    let ui_weak = ui.as_weak();
    let pinned_clone = pinned_paths.clone();
    ui.on_unpin_folder(move |path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let path_str = path.to_string();
        let mut pins = pinned_clone.borrow_mut();
        let before = pins.len();
        pins.retain(|p| p != &path_str);
        if pins.len() != before {
            sync_sidebar_pins(&ui, &pins);
            drop(pins);
            save_from_ui(&ui);
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_open_in_terminal(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let sel = ui.get_selected_index();
        let target = if sel >= 0 {
            ui.get_files()
                .row_data(sel as usize)
                .filter(|e| e.is_dir && !e.path.is_empty())
                .map(|e| PathBuf::from(e.path.as_str()))
        } else {
            None
        }
        .or_else(|| {
            let cur = ui.get_current_path().to_string();
            (!cur.is_empty()).then(|| PathBuf::from(cur))
        })
        .unwrap_or_else(|| xdg::home_dir().unwrap_or_else(|| PathBuf::from("/")));

        if let Err(err) = xdg::open_in_terminal(&target) {
            eprintln!("folder-lab: {err}");
        }
    });

    let ui_weak = ui.as_weak();
    let show_hidden_clone = show_hidden.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    let notifier_clone = notifier.clone();
    ui.on_compress_selected(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let current_str = ui.get_current_path().to_string();
        if current_str.is_empty() {
            return;
        }
        let sel = ui.get_selected_index();
        if sel < 0 {
            return;
        }
        let Some(entry) = ui.get_files().row_data(sel as usize) else { return };
        let src = PathBuf::from(entry.path.as_str());
        let dest_dir = PathBuf::from(&current_str);
        match compress_entry(&src, &dest_dir) {
            Ok(_) => {
                notifier_clone.notify(notifications::NotificationRequest {
                    summary: "Archive created".into(),
                    body: format!("Created archive for \"{}\"", entry.name),
                    icon: "package-x-generic".into(),
                    actions: vec![(
                        "open",
                        "Open folder",
                        notifications::NotificationAction::OpenFolder(dest_dir.clone()),
                    )],
                });
            }
            Err(err) => eprintln!("folder-lab: {err}"),
        }
        apply_directory(
            &ui,
            &dest_dir,
            *show_hidden_clone.borrow(),
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
    });

    let ui_weak = ui.as_weak();
    let show_hidden_clone = show_hidden.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    let notifier_clone = notifier.clone();
    ui.on_extract_here(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let current_str = ui.get_current_path().to_string();
        if current_str.is_empty() {
            return;
        }
        let sel = ui.get_selected_index();
        if sel < 0 {
            return;
        }
        let Some(entry) = ui.get_files().row_data(sel as usize) else { return };
        let archive = PathBuf::from(entry.path.as_str());
        let dest_dir = PathBuf::from(&current_str);
        match extract_archive_here(&archive, &dest_dir) {
            Ok(_) => {
                notifier_clone.notify(notifications::NotificationRequest {
                    summary: "Extraction complete".into(),
                    body: format!("Extracted \"{}\"", entry.name),
                    icon: "package-x-generic".into(),
                    actions: vec![(
                        "open",
                        "Open folder",
                        notifications::NotificationAction::OpenFolder(dest_dir.clone()),
                    )],
                });
            }
            Err(err) => eprintln!("folder-lab: {err}"),
        }
        apply_directory(
            &ui,
            &dest_dir,
            *show_hidden_clone.borrow(),
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
    });

    let ui_weak = ui.as_weak();
    let sys_clip_clone = sys_clipboard.clone();
    ui.on_copy_path(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let sel = ui.get_selected_index();
        let target = if sel >= 0 {
            ui.get_files()
                .row_data(sel as usize)
                .filter(|e| !e.path.is_empty())
                .map(|e| e.path.to_string())
        } else {
            None
        }
        .unwrap_or_else(|| ui.get_current_path().to_string());
        if target.is_empty() {
            return;
        }
        if let Some(cb) = sys_clip_clone.borrow_mut().as_mut() {
            if let Err(err) = cb.set_text(target) {
                eprintln!("folder-lab: clipboard error: {err}");
            }
        }
    });

    let ui_weak = ui.as_weak();
    let show_hidden_clone = show_hidden.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_create_shortcut(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let current_str = ui.get_current_path().to_string();
        if current_str.is_empty() {
            return;
        }
        let sel = ui.get_selected_index();
        if sel < 0 {
            return;
        }
        let Some(entry) = ui.get_files().row_data(sel as usize) else { return };
        let target = PathBuf::from(entry.path.as_str());
        let dest_dir = PathBuf::from(&current_str);
        if let Err(err) = create_shortcut(&target, &dest_dir) {
            eprintln!("folder-lab: could not create shortcut: {err}");
        }
        apply_directory(
            &ui,
            &dest_dir,
            *show_hidden_clone.borrow(),
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
    });

    let ui_weak = ui.as_weak();
    let prop_clone = properties_target.clone();
    let icon_theme_clone = icon_theme.clone();
    let properties_calc_gen_clone = properties_calc_gen.clone();
    ui.on_open_properties(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        properties_calc_gen_clone.fetch_add(1, Ordering::SeqCst);
        let sel = ui.get_selected_index();
        if ui.get_browse_state() == BrowseState::Home && sel >= 0 {
            if let Some(disk) = ui.get_disks().row_data(sel as usize) {
                let d = get_disk_details(&disk);
                let free = d.free_space.clone();
                let total = d.total_space.clone();
                *prop_clone.borrow_mut() = None;
                ui.set_properties_data(ItemProperties {
                    name: d.name,
                    path: d.location.clone(),
                    file_type: d.file_type,
                    mime_type: "".into(),
                    is_dir: true,
                    size: format!("{} free of {}", free, total).into(),
                    size_on_disk: "".into(),
                    items: "".into(),
                    date_modified: "-".into(),
                    date_accessed: "-".into(),
                    date_created: "-".into(),
                    owner: "-".into(),
                    group: "-".into(),
                    octal_mode: "".into(),
                    fs_type: d.fs_type,
                    mount_point: d.location,
                    device: d.device,
                    free_space: free,
                    total_space: total,
                    icon_name: "".into(),
                    owner_r: false,
                    owner_w: false,
                    owner_x: false,
                    group_r: false,
                    group_w: false,
                    group_x: false,
                    other_r: false,
                    other_w: false,
                    other_x: false,
                    can_chmod: false,
                    icon: d.icon,
                });
                ui.set_properties_visible(true);
            }
            return;
        }

        let target = if sel >= 0 {
            ui.get_files()
                .row_data(sel as usize)
                .filter(|e| !e.path.is_empty())
                .map(|e| PathBuf::from(e.path.as_str()))
        } else {
            let cur = ui.get_current_path().to_string();
            (!cur.is_empty()).then(|| PathBuf::from(cur))
        };
        let Some(path) = target else { return };
        let details = get_file_details(&path, &icon_theme_clone);
        let is_dir = details.is_dir;
        let meta = fs::metadata(&path).ok();
        let fs_info = item_details::filesystem_info(&path);
        let mime = xdg::mime_for_path(&path);
        let icon_name = if is_dir {
            xdg::folder_icon(&path).unwrap_or_default()
        } else {
            String::new()
        };
        let size_on_disk = if is_dir {
            "-".to_string()
        } else {
            item_details::describe_size(item_details::on_disk_size(&path))
        };
        let perms = get_permissions(&path).ok();
        let (owner, group, octal, or, ow, ox, gr, gw, gx, tr, tw, tx, can_chmod, mode) =
            if let Some(p) = perms {
                (
                    p.owner.clone(),
                    p.group.clone(),
                    p.octal_string(),
                    p.owner_r,
                    p.owner_w,
                    p.owner_x,
                    p.group_r,
                    p.group_w,
                    p.group_x,
                    p.other_r,
                    p.other_w,
                    p.other_x,
                    true,
                    p.mode,
                )
            } else {
                (
                    "-".into(),
                    "-".into(),
                    "".into(),
                    false,
                    false,
                    false,
                    false,
                    false,
                    false,
                    false,
                    false,
                    false,
                    false,
                    0,
                )
            };
        *prop_clone.borrow_mut() = can_chmod.then_some((path.clone(), mode));
        ui.set_properties_data(ItemProperties {
            name: details.name,
            path: path.to_string_lossy().into_owned().into(),
            file_type: details.file_type,
            mime_type: xdg::mime_description(&mime).into(),
            is_dir,
            size: details.size,
            size_on_disk: size_on_disk.into(),
            items: if is_dir { "Calculating...".into() } else { "".into() },
            date_modified: details.date_modified,
            date_accessed: item_details::format_time(
                meta.as_ref().and_then(|m| m.accessed().ok()),
            )
            .into(),
            date_created: item_details::format_time(
                meta.as_ref().and_then(|m| m.created().ok()),
            )
            .into(),
            owner: owner.into(),
            group: group.into(),
            octal_mode: octal.into(),
            fs_type: if fs_info.fs_type.is_empty() { "-".into() } else { fs_info.fs_type.clone().into() },
            mount_point: if fs_info.mount_point.is_empty() { "-".into() } else { fs_info.mount_point.clone().into() },
            device: if fs_info.device.is_empty() { "-".into() } else { fs_info.device.clone().into() },
            free_space: if fs_info.total > 0 { format_size(fs_info.free).into() } else { "".into() },
            total_space: if fs_info.total > 0 { format_size(fs_info.total).into() } else { "".into() },
            icon_name: icon_name.into(),
            owner_r: or,
            owner_w: ow,
            owner_x: ox,
            group_r: gr,
            group_w: gw,
            group_x: gx,
            other_r: tr,
            other_w: tw,
            other_x: tx,
            can_chmod,
            icon: details.icon,
        });
        ui.set_properties_visible(true);

        if is_dir {
            // Folder sizes are not known upfront: walk the tree off the UI
            // thread and fill the dialog in once the total is ready.
            item_details::update_properties(&ui, &properties_calc_gen_clone, path);
        }
    });

    let ui_weak = ui.as_weak();
    let prop_clone = properties_target.clone();
    ui.on_apply_properties_permissions(move |or, ow, ox, gr, gw, gx, tr, tw, tx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut guard = prop_clone.borrow_mut();
        let Some((path, existing_mode)) = guard.as_mut() else { return };
        let new_mode = PermissionsInfo::from_flags(
            or,
            ow,
            ox,
            gr,
            gw,
            gx,
            tr,
            tw,
            tx,
            *existing_mode,
        );
        if let Err(err) = set_permissions_mode(path, new_mode) {
            eprintln!("folder-lab: chmod failed: {err}");
            return;
        }
        *existing_mode = new_mode;
        let mut props = ui.get_properties_data();
        props.octal_mode = format!("{:03o}", new_mode & 0o777).into();
        ui.set_properties_data(props);
    });

    // ── Icon chooser ───────────────────────────────────────────────────────
    // Full icon-name list of the current category; the search box filters it
    // before the images are loaded.
    let picker_names: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));

    let ui_weak = ui.as_weak();
    let icon_theme_clone = icon_theme.clone();
    let picker_names_clone = picker_names.clone();
    ui.on_icon_picker_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut categories: Vec<SharedString> = vec!["All".into()];
        categories.extend(icon_theme_clone.contexts().into_iter().map(SharedString::from));
        let default_category = if categories.iter().any(|c| c.as_str() == "Places") {
            "Places"
        } else {
            "All"
        };
        ui.set_icon_picker_categories(ModelRc::new(VecModel::from(categories)));
        ui.set_icon_picker_category(default_category.into());
        ui.set_icon_picker_search("".into());
        ui.set_icon_picker_image_path("".into());
        ui.set_icon_picker_selected(ui.get_properties_data().icon_name);
        *picker_names_clone.borrow_mut() = icon_theme_clone.icon_names(default_category);
        refresh_icon_picker(&ui, &icon_theme_clone, "", &picker_names_clone);
        ui.set_icon_picker_visible(true);
    });

    let ui_weak = ui.as_weak();
    let icon_theme_clone = icon_theme.clone();
    let picker_names_clone = picker_names.clone();
    ui.on_icon_picker_category_changed(move |category| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_icon_picker_category(category.clone());
        *picker_names_clone.borrow_mut() = icon_theme_clone.icon_names(&category);
        let search = ui.get_icon_picker_search().to_string();
        refresh_icon_picker(&ui, &icon_theme_clone, &search, &picker_names_clone);
    });

    let ui_weak = ui.as_weak();
    let icon_theme_clone = icon_theme.clone();
    let picker_names_clone = picker_names.clone();
    ui.on_icon_picker_search_changed(move |text| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_icon_picker_search(text.clone());
        refresh_icon_picker(&ui, &icon_theme_clone, &text, &picker_names_clone);
    });

    let ui_weak = ui.as_weak();
    ui.on_icon_picker_icon_selected(move |name| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_icon_picker_selected(name);
        }
    });

    let ui_weak = ui.as_weak();
    let icon_theme_clone = icon_theme.clone();
    ui.on_icon_picker_accepted(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let icon_name = ui.get_icon_picker_selected().to_string();
        apply_item_icon(&ui, &icon_theme_clone, &icon_name);
    });

    let ui_weak = ui.as_weak();
    let icon_theme_clone = icon_theme.clone();
    ui.on_icon_picker_use_image(move |path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let expanded = if let Some(rest) = path.strip_prefix("~/") {
            xdg::home_dir()
                .map(|home| home.join(rest).to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string())
        } else {
            path.to_string()
        };
        if apply_item_icon(&ui, &icon_theme_clone, &expanded) {
            ui.set_icon_picker_visible(false);
        }
    });


    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_open_item_location(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let sel = ui.get_selected_index();
        if sel < 0 {
            return;
        }
        let Some(entry) = ui.get_files().row_data(sel as usize) else { return };
        let item_path = PathBuf::from(entry.path.as_str());
        let Some(parent) = item_path.parent() else { return };
        let resolved = parent.canonicalize().unwrap_or_else(|_| parent.to_path_buf());
        let mut mgr = tab_clone.borrow_mut();
        mgr.push(NavTarget::Directory(resolved.clone()));
        mgr.sync_ui(&ui);
        drop(mgr);
        apply_directory(
            &ui,
            &resolved,
            *show_hidden_clone.borrow(),
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
        let files = ui.get_files();
        for i in 0..files.row_count() {
            if let Some(f) = files.row_data(i) {
                if f.name == entry.name {
                    ui.set_selected_index(i as i32);
                    break;
                }
            }
        }
    });

    // ── Tabs (New / Close / Switch / Open in new tab) ───────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let trash_clone = trash_items.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_new_tab(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if !ui.get_tabs_enabled() {
            return;
        }
        let mut mgr = tab_clone.borrow_mut();
        let target = NavTarget::Home;
        mgr.open_new_tab(target.clone());
        ui.set_selected_recent_group("".into());
        mgr.sync_ui(&ui);
        drop(mgr);
        apply_nav_target(
            &ui,
            &target,
            *show_hidden_clone.borrow(),
            &trash_clone,
            &recent_clone,
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
    });

    let ui_weak = ui.as_weak();
    ui.on_sidebar_drives_toggled(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_sidebar_drives_enabled(enabled);
        save_from_ui(&ui);
    });

    let ui_weak = ui.as_weak();
    let pinned_clone = pinned_paths.clone();
    ui.on_import_kde_pins_toggled(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_import_kde_pins(enabled);
        sync_sidebar_pins(&ui, &pinned_clone.borrow());
        save_from_ui(&ui);
    });

    let ui_weak = ui.as_weak();
    let pinned_clone = pinned_paths.clone();
    ui.on_import_gnome_pins_toggled(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_import_gnome_pins(enabled);
        sync_sidebar_pins(&ui, &pinned_clone.borrow());
        save_from_ui(&ui);
    });

    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let trash_clone = trash_items.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_open_in_new_tab(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if !ui.get_tabs_enabled() {
            return;
        }
        let sel = ui.get_selected_index();
        let target = if sel >= 0 {
            match ui.get_browse_state() {
                BrowseState::Home => ui.get_disks().row_data(sel as usize).map(|d| {
                    let p = PathBuf::from(d.mount.to_string());
                    NavTarget::Directory(p.canonicalize().unwrap_or(p))
                }),
                BrowseState::Directory | BrowseState::Recent => ui
                    .get_files()
                    .row_data(sel as usize)
                    .filter(|e| e.is_dir && !e.path.is_empty())
                    .map(|e| {
                        let p = PathBuf::from(e.path.as_str());
                        NavTarget::Directory(p.canonicalize().unwrap_or(p))
                    }),
                _ => None,
            }
        } else {
            let cur = ui.get_current_path().to_string();
            (!cur.is_empty()).then(|| NavTarget::Directory(PathBuf::from(cur)))
        };
        let Some(target) = target else { return };
        let mut mgr = tab_clone.borrow_mut();
        mgr.open_new_tab(target.clone());
        ui.set_selected_recent_group("".into());
        mgr.sync_ui(&ui);
        drop(mgr);
        apply_nav_target(
            &ui,
            &target,
            *show_hidden_clone.borrow(),
            &trash_clone,
            &recent_clone,
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
    });

    let ui_weak = ui.as_weak();
    ui.on_sidebar_drives_toggled(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_sidebar_drives_enabled(enabled);
        save_from_ui(&ui);
    });

    let ui_weak = ui.as_weak();
    let pinned_clone = pinned_paths.clone();
    ui.on_import_kde_pins_toggled(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_import_kde_pins(enabled);
        sync_sidebar_pins(&ui, &pinned_clone.borrow());
        save_from_ui(&ui);
    });

    let ui_weak = ui.as_weak();
    let pinned_clone = pinned_paths.clone();
    ui.on_import_gnome_pins_toggled(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_import_gnome_pins(enabled);
        sync_sidebar_pins(&ui, &pinned_clone.borrow());
        save_from_ui(&ui);
    });

    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let trash_clone = trash_items.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_switch_tab(move |idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        if idx < 0 {
            return;
        }
        let mut mgr = tab_clone.borrow_mut();
        let Some(target) = mgr.switch_to(idx as usize) else { return };
        let recent_grp = mgr.current().selected_recent_group.clone();
        let saved_sel = mgr.current().selected_index;
        mgr.sync_ui(&ui);
        drop(mgr);

        ui.set_selected_recent_group(recent_grp.into());
        apply_nav_target(
            &ui,
            &target,
            *show_hidden_clone.borrow(),
            &trash_clone,
            &recent_clone,
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
        let max_count = if ui.get_browse_state() == BrowseState::Home {
            ui.get_disks().row_count() as i32
        } else {
            ui.get_files().row_count() as i32
        };
        if saved_sel >= 0 && saved_sel < max_count {
            ui.set_selected_index(saved_sel);
            update_details_for_selection(&ui, &folder_calc_gen_clone, &icon_theme_clone);
        }
    });

    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let trash_clone = trash_items.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_close_tab(move |idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        if idx < 0 {
            return;
        }
        let mut mgr = tab_clone.borrow_mut();
        let Some(target) = mgr.close_tab(idx as usize) else { return };
        let recent_grp = mgr.current().selected_recent_group.clone();
        let saved_sel = mgr.current().selected_index;
        mgr.sync_ui(&ui);
        drop(mgr);

        ui.set_selected_recent_group(recent_grp.into());
        apply_nav_target(
            &ui,
            &target,
            *show_hidden_clone.borrow(),
            &trash_clone,
            &recent_clone,
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
        let max_count = if ui.get_browse_state() == BrowseState::Home {
            ui.get_disks().row_count() as i32
        } else {
            ui.get_files().row_count() as i32
        };
        if saved_sel >= 0 && saved_sel < max_count {
            ui.set_selected_index(saved_sel);
            update_details_for_selection(&ui, &folder_calc_gen_clone, &icon_theme_clone);
        }
    });

    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    ui.on_close_current_tab(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if !ui.get_tabs_enabled() {
            return;
        }
        let active = tab_clone.borrow().active as i32;
        ui.invoke_close_tab(active);
    });

    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    ui.on_next_tab(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if !ui.get_tabs_enabled() {
            return;
        }
        let (next, len) = {
            let mgr = tab_clone.borrow();
            ((mgr.active + 1) % mgr.tabs.len(), mgr.tabs.len())
        };
        if len > 1 {
            ui.invoke_switch_tab(next as i32);
        }
    });

    // ── Toggle Hidden files ───────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    let show_hidden_clone = show_hidden.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_toggle_hidden(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut val = show_hidden_clone.borrow_mut();
        *val = !*val;
        let is_hidden = *val;
        drop(val);
        ui.set_show_hidden(is_hidden);

        let current_str = ui.get_current_path().to_string();
        if !current_str.is_empty() {
            apply_directory(
                &ui,
                &PathBuf::from(&current_str),
                is_hidden,
                &folder_calc_gen_clone,
                &thumb_gen_clone,
                &icon_theme_clone,
                &clip_clone.borrow(),
            );
        }
    });

    // ── Settings feature toggles (Tabs / Thumbnails) ──────────────────────────
    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    ui.on_tabs_enabled_toggled(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_tabs_enabled(enabled);
        tab_clone.borrow().sync_ui(&ui);
        save_from_ui(&ui);
    });

    let ui_weak = ui.as_weak();
    let tab_clone = tab_mgr.clone();
    let show_hidden_clone = show_hidden.clone();
    let trash_clone = trash_items.clone();
    let recent_clone = recent_items.clone();
    let clip_clone = clipboard.clone();
    let folder_calc_gen_clone = folder_calc_gen.clone();
    let thumb_gen_clone = thumb_gen.clone();
    let icon_theme_clone = icon_theme.clone();
    ui.on_thumbnails_enabled_toggled(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_thumbnails_enabled(enabled);
        save_from_ui(&ui);

        let target = tab_clone.borrow().current().nav.current().clone();
        apply_nav_target(
            &ui,
            &target,
            *show_hidden_clone.borrow(),
            &trash_clone,
            &recent_clone,
            &folder_calc_gen_clone,
            &thumb_gen_clone,
            &icon_theme_clone,
            &clip_clone.borrow(),
        );
    });

    let ui_weak = ui.as_weak();
    ui.on_sidebar_drives_toggled(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_sidebar_drives_enabled(enabled);
        save_from_ui(&ui);
    });

    let ui_weak = ui.as_weak();
    let pinned_clone = pinned_paths.clone();
    ui.on_import_kde_pins_toggled(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_import_kde_pins(enabled);
        sync_sidebar_pins(&ui, &pinned_clone.borrow());
        save_from_ui(&ui);
    });

    let ui_weak = ui.as_weak();
    let pinned_clone = pinned_paths.clone();
    ui.on_import_gnome_pins_toggled(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_import_gnome_pins(enabled);
        sync_sidebar_pins(&ui, &pinned_clone.borrow());
        save_from_ui(&ui);
    });

    // ── Theme Selection ───────────────────────────────────────────────────────
    let ui_weak = ui.as_weak();
    ui.on_theme_selected(move |preference| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.global::<Theme>().set_preference(preference);
        save_from_ui(&ui);
    });

    let ui_weak = ui.as_weak();
    ui.on_custom_colors_changed(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        apply_custom_hexes(&ui);
        save_from_ui(&ui);
    });

    ui.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_manager_tracks_independent_history_and_closing() {
        let mut mgr = TabManager::new(NavTarget::Home);
        assert_eq!(mgr.tabs.len(), 1);
        assert_eq!(mgr.current().title(), "This PC");

        mgr.open_new_tab(NavTarget::Directory(PathBuf::from("/tmp")));
        assert_eq!(mgr.tabs.len(), 2);
        assert_eq!(mgr.active, 1);
        assert_eq!(mgr.current().title(), "tmp");

        mgr.push(NavTarget::Trash);
        assert!(mgr.current().nav.can_back());

        // Switching back to tab 0 keeps its independent history intact.
        assert_eq!(mgr.switch_to(0), Some(NavTarget::Home));
        assert!(!mgr.current().nav.can_back());

        assert_eq!(mgr.close_tab(1), Some(NavTarget::Home));
        assert_eq!(mgr.tabs.len(), 1);
        assert_eq!(mgr.close_tab(0), None);
    }
}
