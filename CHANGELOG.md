# Changelog

All notable releases for **AdbDeck** follow the [`YYMMDD-HHMM` UTC versioning format](https://github.com/askairt/cineratv) (`vYYMMDD-HHMM` git tags).

## [261225-1239] - 2026-12-25

### Fixed
- **Left-Panel Column Resizing (`egui_extras` ID Collision)**: Scoped left and right dual panes with unique `id_salt`s (`adbdeck_pane_left` / `adbdeck_pane_right` + `ui.push_id` per table) so `resize_column(i)` handles never collide between `PC Local` and `Android Device`.
- **Bounded Table Columns**: Removed the outer horizontal `ScrollArea` and bounded every column with `.range(min..=max).clip(true)` so dragging `Name | Size | Modified` never overflows or hides columns.
- **Header & Disk Bar Alignment**: Moved `PC Local` drive pills onto a matching pill row so both table headers align on the same horizontal baseline, populated `PC Local` disk usage on startup, and widened `Owner` so UIDs render without truncation.

### Changed
- **Vector Menu Icons**: Replaced missing-glyph `▾` buttons with custom SVG-style vector **Eye** (`View`) and **Wrench** (`Tools`) icons plus crisp vector down-chevrons, and improved unchecked checkbox border contrast.

## [261225-1228] - 2026-12-25

### Fixed
- **Dual-Pane Column Resizing**: Replaced non-resizable `Column::exact(...)` columns with `Column::initial(...).at_least(...).clip(true)` in both Local PC and Android file tables and wrapped each table in its own horizontal `ScrollArea` so resizing never overflows.
- **Dual-Remote Table ID Collision**: Assigned distinct `table_id`s (`remote_file_table_a` / `remote_file_table_b`) so resizing one Android pane never corrupts the other.
- **Pane Clipping & Splitter**: Bounded left and right panes strictly via `UiBuilder::max_rect` + `clip_rect` and added a draggable vertical split divider (`dual_split_ratio`, persisted in `config.json`).

### Changed
- **Compact Grouped Top Toolbar**: Reorganized top bar into compact **`View ▾`** and **`Tools ▾`** dropdown menus plus `28×28` square vector icon buttons (Dual Pane, Dual Remote, Quick Preview, Screenshot, CRT Filter cycle, Theme toggle, Settings) so controls never overlap even when Dual Remote is active.

### Added
- **CRT Filter (`Off` / `Static` / `Animated`)**: Non-interactive foreground overlay with scanlines, phosphor tint, edge vignette, and (in Animated mode) a rolling refresh beam, subtle flicker, and sparse static specks. Toggle from the top-bar icon button, **View ▾**, or **Settings** (persisted in `config.json`).

## [261225-1212] - 2026-12-25

Initial public release of **AdbDeck** — a lightweight, single-executable Windows ADB File Manager GUI built in Rust (`eframe`/`egui` + `glow`) with a direct ADB TCP protocol engine (`127.0.0.1:5037`).

### Highlights
- **Direct ADB TCP Streaming Engine**: `LIS2`/`STA2` 64-bit (`>4 GiB`) directory/stat with fallback to `LIST`/`STAT`, chunked `64 KiB` `SEND`/`RECV` streaming in constant memory, socket timeouts, cooperative pause/resume, instant cancel with partial-file cleanup, and `host:track-devices-l` hot-plug detection.
- **Reliable Big-File & Batch Transfers**: Incremental background scanner, EWMA speed/ETA, 60s mesh-shaded throughput sparkline, conflict resolver (`Overwrite` / `Skip` / `Auto-Rename` / `Resume` / `Cancel All`), resumable push/pull (`cat >>` / `tail -c +offset`), optional post-transfer SHA-256 verification, bandwidth throttling, folder sync/diff, and opt-in Tar Turbo Mode for many small files.
- **Modern Dual-Pane File Browser**: Bundled **Inter** + **JetBrains Mono** typography, persisted UI Font Scale (`85%–140%`), layered slate Dark & crisp Light themes, `28px` calm-density rows with color-coded file badges (`DIR`, `APK`, `IMG`, `MED`, `ZIP`, `TXT`, `DOC`, `LNK`, `BIN`), directory tabs, Dual-Remote mode, storage space bars (`GetDiskFreeSpaceExW` / `df -k`), quick preview panel (text, images, APK metadata), batch rename, global remote search, and drag-and-drop push from Windows Explorer.
- **Multi-Tab ANSI Terminal & Logcat**: Direct `shell,v2` raw stream (with fallback to `shell:`), `vte` ANSI color rendering, independent bounded 10,000-line ring buffers (`+ Shell`, `+ Root su`), quick snippets, and filterable Logcat with `.txt` export.
- **Root Tools & App Manager**: Auto-probes Magisk / KernelSU / APatch / SuperSU / `adb root`, persistent framed `su` session, root-staged push/pull via `/data/local/tmp`, visual `chmod`/`chown`/`restorecon` modal, mount/remount RW/RO manager, SELinux toggle, Root Module Manager (`/data/adb/modules`), App Manager tab (extract APK, force stop, clear data, disable/enable, uninstall, root `tar` backup), Wireless ADB pair/connect/disconnect, screenshot (`screencap -p`), `scrcpy` launcher, and reboot menu.
- **Packaging & Quality**: Embedded multi-size Windows app icon (`16–256px`), clean window shutdown (`DeviceTracker::stop()` socket shutdown), crash-safe panic log, and 9 unit/mock-server tests.
