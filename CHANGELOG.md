# Changelog

All notable releases for **AdbDeck** follow the [`YYMMDD-HHMM` UTC versioning format](https://github.com/askairt/cineratv) (`vYYMMDD-HHMM` git tags).

## [261225-1212] - 2026-12-25

Initial public release of **AdbDeck** — a lightweight, single-executable Windows ADB File Manager GUI built in Rust (`eframe`/`egui` + `glow`) with a direct ADB TCP protocol engine (`127.0.0.1:5037`).

### Highlights
- **Direct ADB TCP Streaming Engine**: `LIS2`/`STA2` 64-bit (`>4 GiB`) directory/stat with fallback to `LIST`/`STAT`, chunked `64 KiB` `SEND`/`RECV` streaming in constant memory, socket timeouts, cooperative pause/resume, instant cancel with partial-file cleanup, and `host:track-devices-l` hot-plug detection.
- **Reliable Big-File & Batch Transfers**: Incremental background scanner, EWMA speed/ETA, 60s mesh-shaded throughput sparkline, conflict resolver (`Overwrite` / `Skip` / `Auto-Rename` / `Resume` / `Cancel All`), resumable push/pull (`cat >>` / `tail -c +offset`), optional post-transfer SHA-256 verification, bandwidth throttling, folder sync/diff, and opt-in Tar Turbo Mode for many small files.
- **Modern Dual-Pane File Browser**: Bundled **Inter** + **JetBrains Mono** typography, persisted UI Font Scale (`85%–140%`), layered slate Dark & crisp Light themes, `28px` calm-density rows with color-coded file badges (`DIR`, `APK`, `IMG`, `MED`, `ZIP`, `TXT`, `DOC`, `LNK`, `BIN`), directory tabs, Dual-Remote mode, storage space bars (`GetDiskFreeSpaceExW` / `df -k`), quick preview panel (text, images, APK metadata), batch rename, global remote search, and drag-and-drop push from Windows Explorer.
- **Multi-Tab ANSI Terminal & Logcat**: Direct `shell,v2` raw stream (with fallback to `shell:`), `vte` ANSI color rendering, independent bounded 10,000-line ring buffers (`+ Shell`, `+ Root su`), quick snippets, and filterable Logcat with `.txt` export.
- **Root Tools & App Manager**: Auto-probes Magisk / KernelSU / APatch / SuperSU / `adb root`, persistent framed `su` session, root-staged push/pull via `/data/local/tmp`, visual `chmod`/`chown`/`restorecon` modal, mount/remount RW/RO manager, SELinux toggle, Root Module Manager (`/data/adb/modules`), App Manager tab (extract APK, force stop, clear data, disable/enable, uninstall, root `tar` backup), Wireless ADB pair/connect/disconnect, screenshot (`screencap -p`), `scrcpy` launcher, and reboot menu.
- **Packaging & Quality**: Embedded multi-size Windows app icon (`16–256px`), clean window shutdown (`DeviceTracker::stop()` socket shutdown), crash-safe panic log, and 9 unit/mock-server tests.
