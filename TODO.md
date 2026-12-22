# TODO

Feature ideas collected from the two reference projects kept in the repository:

- `reflance/hyprfm` — Qt6/QML file manager for Hyprland/Wayland.
- `refrance/cosmic-files` — COSMIC Files (Rust) from System76, with screenshots in the same folder.
- KDE Dolphin 26.12 — installed on this machine; researched from its handbook
  (`/usr/share/doc/HTML/en/dolphin/index.docbook`), desktop entry and CLI.

The tag after each idea shows where it comes from:

- `(H)` = HyprFM
- `(C)` = COSMIC Files
- `(D)` = KDE Dolphin
- `(H+C)` = both

Goal: review the ideas, pick what fits Folder Lab, and turn the chosen ones into concrete tasks.

---

## Current state (from today's code)

- Browsing drives and folders, with a This PC home screen.
- Navigation: Home, direct path, back/forward, parent folder, refresh.
- Opening files with their default application (double-click / Enter), resolved through
  `.desktop` entries and `mimeapps.list`, with an `xdg-open` fallback.
- Right-click menu shell with working **Open** and **Open with…**, plus an application
  chooser dialog (grid of apps, MIME label, set-as-default).
- Sorting by field (name/size/date/type) and direction.
- Multiple view modes (large/medium/small icons, list, details, tiles, content) with icon size.
- Details pane for the selected item.
- Show/hide hidden files.
- New folder, delete, copy/cut/paste (basic).
- Keyboard navigation, arrow keys, and jump-to-letter.
- Many themes (light/dark/system) plus custom colors; settings are persisted.

---

## Standards baseline: freedesktop.org & XDG

Folder Lab should behave like a first-class citizen of Linux desktops by following the
[freedesktop.org specifications](https://specifications.freedesktop.org/). These are not
optional polish: other apps, the desktop and the user's session all rely on them.

### Core specifications

- [x] **[XDG Base Directory](https://specifications.freedesktop.org/basedir-spec/latest/)** — keep config in `$XDG_CONFIG_HOME/folder-lab`, data in `$XDG_DATA_HOME`, cache in `$XDG_CACHE_HOME`, session state in `$XDG_STATE_HOME`; never hardcode `~/.config` or `~/.local`.
- [x] **[XDG User Directories](https://specifications.freedesktop.org/user-dirs-spec/latest/)** — resolve Home/Desktop/Documents/Downloads/Music/Pictures/Videos/Templates/Public from `user-dirs.dirs` (via `xdg-user-dir`), not from English folder names.
- [x] **[Desktop Entry Specification](https://specifications.freedesktop.org/desktop-entry-spec/latest/)** — parse `.desktop` files properly: `Exec`, `Icon`, `MimeType`, `Actions`, `Terminal`, `NoDisplay`, `OnlyShowIn`/`NotShowIn`, localized `Name`, and `.directory` files for folder display names.
- [x] **[XDG MIME Applications](https://specifications.freedesktop.org/mime-apps-spec/latest/) + [shared-mime-info](https://gitlab.freedesktop.org/xdg/shared-mime-info)** — use the MIME database for type detection, honor `mimeapps.list` default/added/removed associations, and pick handlers from installed `.desktop` entries.
- [x] **[Icon Theme Specification](https://specifications.freedesktop.org/icon-theme-spec/latest/) + [Icon Naming Specification](https://specifications.freedesktop.org/icon-naming-spec/latest/)** — theme lookup with `hicolor` fallback, standard icon names, and symbolic variants.
- [x] **[Trash Specification](https://specifications.freedesktop.org/trash-spec/latest/)** — per-user trash and per-mount `.Trash-$uid`, `.trashinfo` files with original `Path` and `DeletionDate`, restore, collision handling, and a safe fallback when a trash is unavailable.
- [x] **[Thumbnail Managing Standard](https://specifications.freedesktop.org/thumbnail-spec/latest/)** — cache thumbnails in the shared `~/.cache/thumbnails` layout (URI-hashed names, standard sizes, PNG), so other apps reuse ours and we reuse theirs.
- [x] **[Recent Files Specification](https://specifications.freedesktop.org/recent-file-spec/latest/)** — read/write `recently-used.xbel`, remove entries, and show bookmark groups.

### Desktop integration

- [ ] **[XDG Desktop Portal](https://flatpak.github.io/xdg-desktop-portal/)** — implement or consume `org.freedesktop.portal.FileChooser` (OpenFile/SaveFile) and `OpenURI`; read `org.freedesktop.portal.Settings` for color scheme and accent color.
- [ ] **[Desktop Notifications Specification](https://specifications.freedesktop.org/notification-spec/latest/)** — operation progress/completion notifications with actions such as “Open folder” and “Undo”.
- [ ] **`org.freedesktop.FileManager1` D-Bus interface** — implement `ShowItems`, `ShowFolders`, `ShowItemProperties` so browsers and other apps can reveal a file in Folder Lab.
- [ ] **[D-Bus application activation](https://specifications.freedesktop.org/dbus-specification/latest/) (`org.freedesktop.Application`)** — single instance, `Activate`/`Open`/`OpenXdg`, so `xdg-open` and launchers forward paths to the running window.
- [ ] **XDG Activation** (focus token / startup notification) when paths are opened in an existing instance.
- [ ] **Drag-and-drop conventions** — `text/uri-list` payloads, correct copy vs. move semantics, XDND on X11 and the Wayland data device.
- [ ] **[XDG Autostart](https://specifications.freedesktop.org/autostart-spec/latest/)** — the desktop-icons applet starts with the session.
- [ ] **UDisks2 + GIO/GVfs + Polkit** (freedesktop ecosystem projects) for removable drive and network mounts.
- [ ] **AppStream metadata** (`org.freedesktop.appstream`) so the app appears correctly in software centers.

### Reference documents

- All specifications: <https://specifications.freedesktop.org/>
- Desktop Entry: <https://specifications.freedesktop.org/desktop-entry-spec/latest/>
- Trash: <https://specifications.freedesktop.org/trash-spec/latest/>
- Icon themes: <https://specifications.freedesktop.org/icon-theme-spec/latest/>
- MIME applications: <https://specifications.freedesktop.org/mime-apps-spec/latest/>

---

## Feature ideas

### 1) Views & navigation

- [ ] Grid view with adjustable column count and `Ctrl+Scroll` zoom (H)
- [ ] Detailed view with sortable columns, thumbnails, and per-folder item counts (H)
- [ ] Miller columns (parent · current · live preview) (H)
- [ ] Split pane: two directories side by side (H)
- [ ] Built-in terminal inside the window (H)
- [ ] Breadcrumb path bar with inline editing, `~/` and relative paths, `Tab` completion (H)
- [ ] Kinetic scrolling with momentum and rubber-band overscroll (H)
- [ ] Zoom in / zoom out / reset (H+C)
- [ ] “Folders first” option (C)
- [ ] “Single click to open” option (C)
- [ ] Gallery preview for a set of images (C)
- [ ] Session restore on launch: tabs and window geometry (H)
- [ ] Desktop mode: file icons on the desktop (C, via applet)

### 2) Selection & keyboard

- [ ] Multi-selection (Ctrl/Shift) and rubber-band selection (H+C)
- [ ] Vim keys (`h/j/k/l`) alongside the arrow keys (H)
- [ ] `Home`/`End`/`PageUp`/`PageDown`, with `Shift` to extend the selection (H+C)
- [ ] `Ctrl+A` select all, `Esc` clear selection (C)
- [x] Type-ahead: typing any letter jumps to the matching item (H+C)
- [ ] “Type to search” modes: recursive search / enter path / select first match (C)
- [ ] `Ctrl+Space` preview of the selected item (C)
- [ ] Full right-click context menu that adapts to state (selection/empty/trash/network) (H+C)
- [ ] In-app keyboard shortcut reference (H)
- [ ] Remappable shortcuts from settings (H)

### 3) File operations

- [ ] Multi-item copy/cut/paste in one go (H+C)
- [x] Open files with the default application (double-click / Enter), with `xdg-open` fallback
- [ ] Copy to… / Move to… via a folder picker (C)
- [x] Rename with `F2` (H+C)
- [ ] Bulk rename: find/replace (plain or regex), prefix/suffix, numbered sequence (H)
- [ ] New file, not just new folder (H+C)
- [x] Permanent delete with `Shift+Delete` and confirmation (H+C)
- [ ] Undo/redo for file operations plus an operation history (H+C)
- [ ] Paste conflict dialog: replace / keep both / skip / apply to all (C)
- [ ] Asynchronous operations with progress, speed, ETA, pause and resume (H+C)
- [ ] Bottom progress footer with details and dismiss (C)
- [ ] Drag and drop between panes, tabs, and external apps (H)
- [ ] System clipboard integration, not an internal-only clipboard (H+C)
- [x] Open With… from `.desktop` entries (H+C)
- [ ] Run a file as a program, asking to set the executable bit first (C)
- [x] Copy path (H+C)
- [x] Properties/permissions: owner, group, chmod (C)
- [ ] Custom context actions: commands filtered by extension/MIME with a shortcut (H+C)
- [ ] Checksum calculator (C)

### 4) Trash

- [x] Move to trash instead of permanent deletion (H+C)
- [x] Restore from trash (H+C)
- [x] Empty trash with confirmation (C)
- [x] Trash in the sidebar, sortable by deletion date (C)
- [ ] Open and preview trash items (C)

### 5) Archives

- [x] Compress and extract archives (zip, tar, gz, xz, 7z…) (H+C)
- [ ] “Extract here” and “Extract to…” with password support (C)
- [ ] Create an archive from the selection with type and name choice (H+C)

### 6) Previews & details

- [ ] Quick preview on `Space`: images, video, PDF, text, Markdown, with a metadata sidebar (H)
- [ ] Image and video thumbnails in detailed view (H+C)
- [ ] Standalone thumbnailer service + cache + settings (jobs/memory/max size) (C)
- [ ] Details panel: MIME type, item count, size, created/modified/accessed dates (C)
- [ ] Syntax-highlighted text preview (H)
- [ ] Rendered Markdown preview (H)
- [ ] PDF preview and video poster frames (H)
- [ ] Extended metadata via exiftool (H)

### 7) Search

- [ ] Recursive search inside the current folder (H+C)
- [ ] Instant search in the toolbar, backed by `fd` for speed (H)
- [ ] “Open item location” from search results / recents (C)

### 8) Tabs & windows

- [ ] Full tabs: new, close, reopen closed, switch, jump by number (H+C)
- [x] Multiple windows and “open folder in new window” (H+C)
- [ ] Open in new tab (`Ctrl+Enter`) (H+C)
- [ ] Forward a path to the running window when launched with one, plus `--new-window` (H)
- [ ] Independent history per tab (H)

### 9) Sidebar & bookmarks

- [x] Favorites: Home/Documents/Downloads/Music/Pictures/Videos from XDG user dirs (H+C)
- [x] Add a folder to the sidebar from the context menu (H+C)
- [ ] Reorder favorites by drag and rename them inline (H+C)
- [ ] Remove a sidebar entry or change its label (C)
- [x] Recents plus “clear history” and “remove item” (C)
- [ ] Mounted drives and networks in the sidebar (H+C)
- [ ] Hide quick-access entries from settings (H)
- [ ] Sidebar position (left/right), width, and visibility (H)

### 10) Drives & network

- [ ] Mount/unmount removable drives through udisks2 (H+C)
- [ ] Eject (C)
- [ ] Network connections: SFTP / SMB / FTP / NFS / MTP via gvfs (H+C)
- [ ] “Add network drive” dialog: protocol, address, user, password, domain, remember, anonymous (C)
- [ ] Mount-error dialog with retry (C)

### 11) Desktop & picker integration

- [ ] A file picker (Open/Save) replacing system dialogs through xdg-desktop-portal (H+C)
- [ ] Support: single file/folder/multiple, and save-as (H+C)
- [ ] Glob/MIME filters, suggested name/folder, overwrite confirmation, unique names (H)
- [ ] Desktop icons applet with size/spacing/drives/trash settings (C)
- [ ] Wayland clipboard integration (`wl-clipboard`) (H)
- [ ] Git status overlays in file lists (modified, staged, untracked…) (H)

### 12) Appearance & customization

- [ ] External TOML themes with live reload on save (H)
- [ ] Bundled theme packs (Catppuccin, Rose Pine…) (H)
- [ ] Light/dark theme pair with a toggle (H)
- [ ] Custom SVG icon set (H)
- [ ] Configurable corner radius, fonts, and animation duration (H)
- [ ] Compositor blur on Wayland (Hyprland/KWin) (H)
- [ ] Window transparency and its level (H)
- [ ] Window button layout (`:minimize,maximize,close`) (H)

### 13) Settings & configuration

- [ ] Self-documenting config file (a commented sample regenerated on launch) (H)
- [ ] Remember sort order per folder (H+C)
- [ ] Customize detailed-view columns: show/order/width (size, modified, type, permissions, owner…) (H)
- [ ] Thumbnail settings (C)
- [ ] Desktop settings (icon size, spacing, show drives/trash) (C)
- [ ] Live sync of the theme with the system preference (partially present)

### 14) Performance

- [ ] All heavy I/O off the UI thread, so the window never freezes (H+C)
- [ ] Thumbnail cache with memory and size limits (C)
- [ ] Fast search through an external tool such as `fd` (H)
- [ ] Large selections stay responsive (default in both)

### 15) Accessibility & localization

- [ ] Full RTL support for the Arabic UI (the repo already has Arabic docs)
- [ ] UI localization and translation files (C ships dozens of languages)
- [ ] Shortcut discoverability with an in-app reference (H)

### 16) Packaging & distribution

- [ ] AUR package (H)
- [ ] Flatpak (H)
- [ ] AppImage (H)
- [ ] Nix flake (H)

### 17) KDE Dolphin highlights

What makes Dolphin distinct: deep KDE integration through KIO and Baloo, a very
configurable view, and panels that can be rearranged. Items already listed above
(split view, tabs, terminal, undo, batch rename, trash, places) are not repeated.

- [ ] Three view modes: Icons, Compact, Details, with **expandable folders in Details** (tree view) (D)
- [ ] Per-folder display style memory, plus a View Display Style dialog that applies to the current folder, its subfolders, or all folders, and “restore to defaults” (D)
- [ ] Group By any attribute in every view mode (D)
- [ ] Sort by any attribute, folders first, hidden files last, natural vs. alphabetical sorting (D)
- [ ] Columns from the header: add/remove, drag to reorder, resize, automatic width, side padding (D)
- [ ] “Show additional information” per item in Icons/Compact views (D)
- [ ] Dockable panels (even outside the window) with lock/unlock: Places, Information, Folders tree, Terminal (D)
- [ ] **Folders tree panel** limited to the home directory (D)
- [ ] **Terminal panel synced both ways**: changing the folder in the view updates the terminal, and `cd` in the terminal updates the view (D)
- [ ] Information panel with large preview, rating, tags and comments (D)
- [ ] Split-view actions: copy/move to the other view, split-to-tabs, pop out, focus other view (D)
- [ ] Places bookmark dialog with custom label, location and icon, and a “Dolphin only” option; hide/edit entries; show recently accessed items (D)
- [ ] KIO network transparency: all protocols in one location bar (`sftp://`, `smb://`, `fish://`, `mtp://`…), with remote paths working like local ones (D)
- [ ] “Act as Administrator” view through `kio-admin` with a risk warning (D)
- [ ] Browse archives as folders inside the file manager instead of an external app (D)
- [ ] Filter bar with plain text / glob / regex modes, match case, and “keep filter when changing folders” (D)
- [ ] Search with Baloo indexing: file names or file contents, filters by type / modified date / rating / tags, save a search to Places, advanced search via KFind (D)
- [ ] Undo/redo with descriptive action names (e.g. “Undo: Rename”) (D)
- [ ] Batch rename where `#` becomes a running number, preserving extensions when they differ (D)
- [ ] Compare selected files/folders (Kompare) and disk usage view (Filelight) from the Tools menu (D)
- [ ] Stash: a virtual folder for temporarily parking files (D)
- [ ] Version-control plugins (Git, Mercurial, Subversion, Bazaar): status icons plus commit/update/add/remove actions (D)
- [ ] Downloadable context-menu services and KDE service menus (custom actions from `.desktop` files) (D)
- [ ] Trash retention policy: auto-delete after N days or above a % of the disk, with warning or auto-delete oldest/largest (D)
- [ ] Configurable confirmations for trash, delete, empty trash and closing a window with many tabs (D)
- [ ] Drag-hover opens folders while dragging items (D)
- [ ] Selection markers (`+`/`-`) and item information on hover (D)
- [ ] Configurable double-click on the background: select all, nothing, or a custom command (D)
- [ ] Status bar variants (small / full width / zoom slider / disabled) (D)
- [ ] Tab options: style, close button, always visible, new-tab position, which pane closes in split view, single-window mode (D)
- [ ] Session restore that yields to explicit URL arguments, and a second instance that reuses the current URL (D)
- [ ] Display options: relative/absolute dates, symbolic/octal/combined permissions, long-name truncation, folder size as item count or content size with a recursion limit (D)
- [ ] “Use icons view for folders that mostly contain media” (D)
- [ ] Stop loading a folder, and previews per file type with local/remote max size (D)
- [ ] CLI flags: `--select`, `--split`, `--new-window`, `--sudo/--admin`, `--daemon` (D)
- [ ] D-Bus service `org.kde.dolphin` and a `Meta+E` global shortcut (D)

---

## Suggested priorities (initial opinion)

1. **Safe operations first**: trash + undo + conflict dialog + multi-selection.
2. **Daily use**: rename, open-with, properties, copy path, tabs, search.
3. **Preview and feel**: thumbnails, `Space` preview, Miller columns, split pane.
4. **System integration**: udisks2, gvfs (network), file picker, system clipboard.
5. **Advanced customization**: external themes, custom context actions, column settings.
6. **Standards baseline**: XDG Base Directory, user dirs, trash, MIME apps, `.desktop`
   handling and the `FileManager1` interface as the foundation under all of the above.

> The idea: take from each reference what fits Folder Lab's Explorer-like identity, and
> skip what does not (e.g. Miller columns or rubber-band selection if we do not want them yet).
