# Folder Lab

A file manager for Linux desktops, written in Rust with [Slint](https://slint.dev).

It starts on a Windows Explorer style **This PC** screen with your real mounted
partitions as drive cards (name, device, free space and a usage bar), then
browses folders in a familiar window: tabs, ribbon, address bar, navigation
pane, multiple view modes, details pane and status bar.

## Features

- Lists real partitions only (ext4, btrfs, xfs, vfat, exfat, ntfs, f2fs, ...); loop and zram devices are ignored.
- One card per device, even when a btrfs disk is mounted in several places (`/`, `/home`, `/var`, ...).
- Drive names come from the filesystem label or partition label, with a fallback to the mount point (`OS`, `Boot`, `Home`, ...).
- Browse folders, go back / forward / up, or jump with the address bar; history and tabs per window.
- Multiple view modes (extra large / large / medium / small icons, list, details, tiles, content) with continuous zoom.
- Details pane and a **Properties** dialog with General, Permissions and Details tabs; folder sizes are computed in the background and can be read from or saved to `.directory` (Desktop Entry format).
- Custom item icons from the XDG icon theme (searchable by category) or from any image file on disk.
- System themed icons and thumbnails, following the freedesktop.org Icon Theme and Thumbnail Managing specifications.
- XDG Trash and recent files, archive compression/extraction, open with any installed application (searchable chooser).
- Desktop integration through `org.freedesktop.FileManager1` and the `org.freedesktop.Application` D-Bus interfaces, plus desktop notifications.
- Many themes (light/dark/system and color presets); settings are stored in `~/.config/folder-lab/settings.conf` (a plain `key = value` file, `$XDG_CONFIG_HOME` is respected).

## Build and run

Requirements: a recent stable Rust toolchain and the usual windowing libraries
for your distro (X11 or Wayland, fontconfig, a "Noto Sans" font recommended).

```sh
git clone https://github.com/ahmed-x86/folder_lab.git
cd folder_lab
cargo run --release
```

The project pins Slint `1.18.1` and uses the `femtovg` and `software` renderers on
the `winit` backend.

## Install

The portable layout (binary, desktop entry, AppStream data, man page and hicolor
icons) is installed with:

```sh
sudo make install            # into /usr/local
sudo make install PREFIX=/usr
```

`make uninstall` removes it again. Prebuilt packages (tar.gz, deb, rpm,
pacman, xbps) for every release are published on the
[releases page](https://github.com/ahmed-x86/folder_lab/releases).

## Project layout

```
src/main.rs          window setup, navigation and UI callbacks
src/fs_ops.rs        directory listing, file operations, disk and mount info
src/item_details.rs  folder size / item count walks and their background updates
src/icon_theme.rs    freedesktop.org icon theme lookup
src/xdg.rs           XDG base dirs, MIME database, desktop entries, .directory icons
src/trash.rs         XDG Trash implementation
src/recent.rs        recent files (recently-used.xbel)
src/bookmarks.rs     sidebar bookmarks
src/config.rs        loading/saving settings (~/.config/folder-lab/)
src/dbus_service.rs  FileManager1 and Application D-Bus services
src/thumbnails.rs    freedesktop.org thumbnail cache
build.rs             compiles ui/app.slint
ui/
  app.slint          the window; assembles the sections
  theme.slint        Theme global: all colors, light/dark/system
  types.slint        structs shared with Rust
  components/        small reusable pieces (dialog, cards, menus, ...)
  sections/          parts of the screen (tabs, ribbon, address bar, nav pane, content, status bar)
  icons/             SVG icons
data/                desktop entry, AppStream metadata, man page and hicolor icons
packaging/           rpm spec and Arch PKGBUILD used for distribution packages
.github/workflows/   release workflow (tag builds packages and publishes them)
```

## License

GPL-3.0-only. See [LICENSE](LICENSE).
