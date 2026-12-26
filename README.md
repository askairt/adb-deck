# AdbDeck

[![CI](https://github.com/askairt/adb-deck/actions/workflows/ci.yml/badge.svg)](https://github.com/askairt/adb-deck/actions/workflows/ci.yml)
[![Windows Release](https://github.com/askairt/adb-deck/actions/workflows/release.yml/badge.svg)](https://github.com/askairt/adb-deck/actions/workflows/release.yml)

**AdbDeck** is a lightweight, portable Windows ADB File Manager GUI built in Rust (`eframe`/`egui` + `glow`). It talks directly to the ADB server over TCP (`127.0.0.1:5037`) instead of spawning `adb.exe` per file, eliminating hangs, UI freezes, and crashes when transferring **very large files (>4 GiB)** or **thousands of small files**.

- **Portable single executable**: `~6.2 MB` Windows x64 `.exe` — no Electron, WebView2, or runtime installers required.
- **Readable modern UI**: Bundled **Inter** (`Regular` + `SemiBold`) and **JetBrains Mono** fonts, configurable UI Font Scale (`85%–140%`), layered slate Dark & crisp Light themes, and custom multi-size app icon (`16–256px`).

## Download

Grab the latest release from [GitHub Releases](https://github.com/askairt/adb-deck/releases/latest):

- `AdbDeck-v<version>-windows-x64.exe` — Standalone portable executable
- `AdbDeck-v<version>-windows-x64.zip` — Portable archive with `adb-deck.exe`, `README.md`, and `CHANGELOG.md`
- `SHA256SUMS.txt` — SHA-256 checksums

Verify a download in PowerShell:

```powershell
Get-FileHash .\AdbDeck-v<version>-windows-x64.exe -Algorithm SHA256
```

## Features

### Direct ADB TCP Streaming Engine
- Uses `LIS2` / `STA2` for **64-bit (`u64`) file sizes (>4 GiB)** with automatic fallback to `LIST` / `STAT`.
- Streams `SEND` / `RECV` in **64 KiB `DATA` chunks** in constant memory — never buffers entire files in RAM.
- Socket read/write timeouts, cooperative pause/resume, and immediate cancel with partial-file cleanup.
- Real-time USB & Wi-Fi device hot-plugging via `host:track-devices-l`.

### Transfer Queue & Big-File Reliability
- **Incremental background scanner**: streaming starts immediately without waiting for deep folder pre-scans.
- **Live stream telemetry**: per-file and aggregate progress bars, exact byte counters, rolling EWMA speed, ETA, and 60s throughput sparkline.
- **Conflict Resolution**: `Overwrite`, `Overwrite All`, `Skip`, `Skip All`, `Auto-Rename`, `Resume`, and `Cancel All`.
- **Resumable Push / Pull**: resumes partial pulls via `tail -c +<offset+1>` and partial pushes via streamed `cat >>` append.
- **Auto-Verify SHA-256**: optional post-transfer local vs remote `sha256sum` comparison with `VERIFIED` / `MISMATCH` badges.
- **Bandwidth Throttling**: optional MiB/s limit enforced cleanly without blocking cancellation.
- **Sync / Diff Folder**: compares Local PC vs Android directories by size + mtime with preview checkboxes.
- **Tar Turbo Mode** (opt-in): batches many small files into a single streamed `tar` pipe to eliminate per-file `SYNC` roundtrip overhead.

### Dual-Pane File Browser & Productivity
- Virtualized Local PC ↔ Android panes (`egui_extras::TableBuilder`) built for huge directories, plus **Dual-Remote** (Android ↔ Android) mode.
- Multiple directory tabs per pane and **storage usage bars** (Windows `GetDiskFreeSpaceExW` / Android `df -k`).
- Drag-and-drop push from Windows Explorer, multi-select (`Ctrl`/`Shift`/`Ctrl+A`), bookmarks, instant filter, sortable columns, APK install, SHA-256 properties, and capped `2 MiB` UTF-8 text editor.
- **Quick Preview Side Panel**: text/JSON/XML/logs (capped `256 KiB`), images (`png`/`jpg`/`webp`/`gif`), and APK metadata summary.
- **Batch Rename** (prefix, suffix, find/replace, numbering, collision-checked preview) and **Global Remote Search**.
- Editable bookmarks, root bookmarks, and terminal snippets right inside **Settings**.

### Multi-Tab Terminal & Logcat
- Direct `shell,v2` raw stream (automatic fallback to `shell:`) with `vte` ANSI color rendering.
- Independent bounded `10,000`-line ring buffers per tab (`+ Shell`, `+ Root su`), command history, and quick snippet buttons.
- Filterable **Logcat** tab (`V/D/I/W/E/F` + tag/substring search) with `.txt` export.

### Root Tools & App Manager
- Automatic root capability probe: **Magisk**, **KernelSU**, **APatch**, **SuperSU**, or `adb root`, plus SELinux mode and BusyBox/Toybox detection.
- Persistent framed `su` shell session and root-staged push/pull via `/data/local/tmp` (with automatic cleanup).
- Visual **`chmod` / `chown` / `restorecon`** dialog, **Mount / Remount RW/RO** manager with `dm-verity` diagnostics, SELinux toggle with confirmation, Wireless ADB `pair`/`connect`/`disconnect`, and reboot menu (`System`, `Recovery`, `Bootloader`, `Fastbootd`).
- **Root Module Manager** (`/data/adb/modules`) compatible with APatch / KernelSU / Magisk: inspect `module.prop`, toggle `disable`, install module `.zip`.
- **App Manager** tab: filter User / System apps, **Extract APK**, **Force Stop**, **Clear Cache/Data**, **Disable/Enable**, **Uninstall**, and **Backup Data (root `tar`)**.
- **Screenshot & scrcpy**: one-click streamed `screencap -p` PNG capture and optional `scrcpy.exe` launcher when installed on `PATH`.

## Configuration & Logs

- Config: `%APPDATA%\AdbDeck\config.json`
- Crash log: `%LOCALAPPDATA%\AdbDeck\logs\crash.log`
- `adb.exe` is auto-detected from `PATH`, `C:\Program Files\platform-tools\adb.exe`, `%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe`, or configured in **Settings**.

## Release Versioning Rules

AdbDeck follows the exact release versioning rules from [askairt/cineratv](https://github.com/askairt/cineratv):

- Versions use UTC timestamp format **`YYMMDD-HHMM`** (e.g. `261225-1212`).
- Git tags use **`vYYMMDD-HHMM`** (e.g. `v261225-1212`).
- Numeric `version_code` is computed as `(YY - 20) * 100000000 + MMDD * 10000 + HHMM` (years `20..=41`).
- Tag-pushed releases require a matching `## [YYMMDD-HHMM]` section in [CHANGELOG.md](CHANGELOG.md); CI extracts those notes, packages the `.exe` and `.zip`, computes and verifies `SHA256SUMS.txt`, and publishes the GitHub Release automatically.
- Manual releases can be triggered via **Actions → Windows Release CI → Run workflow** (with optional `custom_version`; blank auto-picks the current UTC minute and bumps past the newest tag).

Verify the version script locally:

```bash
bash ./scripts/test-release-version.sh
```

## Building & Testing from Source

Requires Rust (`stable-x86_64-pc-windows-msvc`) and MSVC Build Tools + Windows SDK:

```powershell
cargo test
cargo test test_live_device_smoke -- --ignored --nocapture   # with Android device connected
cargo build --release
```

If your machine has MSVC Build Tools without the system Windows SDK `Lib` directory, pass `xwin` SDK libs:

```powershell
$x = "$env:LOCALAPPDATA\xwin"
$vc = "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Tools\MSVC\14.51.36231\bin\Hostx64\x64"
$env:PATH = "$vc;$env:PATH"
$env:LIB = "$x\crt\lib\x64;$x\sdk\lib\um\x64;$x\sdk\lib\ucrt\x64"
cargo test
cargo build --release
```
