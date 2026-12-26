pub mod apps_panel;
pub mod browser;
pub mod dialogs;
pub mod dialogs_extra;
pub mod preview;
pub mod root_panel;
pub mod terminal;
pub mod theme;
pub mod transfers;

use crate::adb::apps::{
    list_root_modules, local_disk_space, set_module_disabled, DiskSpace, ModuleInfo,
};
use crate::adb::root::{
    chmod_path, chown_path, list_dir_root, list_mounts, local_sha256, probe_root, read_remote_text,
    remount_partition, restorecon_path, set_selinux_enforcing, write_remote_text, MountEntry,
    RootInfo, RootSession,
};
use crate::adb::sync::{RemoteEntry, SyncClient};
use crate::adb::tracker::{DeviceInfo, DeviceTracker, TrackerEvent};
use crate::adb::{
    find_adb_executable, join_remote, run_adb_cli, shell_quote, start_adb_server, AdbClient,
};
use crate::config::{AppConfig, ThemeMode};
use crate::ops::classify_folder_diff;
use crate::transfer::queue::EnqueueRequest;
use crate::transfer::{TransferDirection, TransferEngine};
use apps_panel::{apps_panel_ui, AppsAction, AppsPanelState};
use browser::{LocalAction, LocalEntry, LocalPane, RemoteAction, RemotePane};
use dialogs_extra::{
    render_batch_rename_dialog, render_search_dialog, render_sync_diff_dialog, BatchRenameDialog,
    SearchDialog, SearchDialogAction, SyncDiffDialog, SyncDialogAction,
};
use preview::{load_preview_local, load_preview_remote, PreviewKind, PreviewState};
use crossbeam_channel::{unbounded, Receiver, Sender};
use dialogs::{
    render_chmod_modal, render_conflict_modal, render_delete_confirm, render_editor_modal,
    render_input_prompt, render_properties_modal, render_settings_dialog, render_wireless_dialog,
    ChmodDialog, DeleteConfirm, InputPrompt, InputPromptKind, PropertiesDialog, SettingsDialog,
    TextEditorDialog, WirelessAction, WirelessDialog,
};
use egui::{Color32, RichText};
use root_panel::{root_panel_ui, RootPanelAction, RootPanelState};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};
use terminal::{LogcatPanel, TerminalPanel};
use crate::audio::{execute_os_power_action, play_fx, PostAction, SoundFx};
use transfers::transfers_ui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BottomTab {
    Transfers,
    Terminal,
    Logcat,
    RootTools,
    Apps,
}

enum AppEvent {
    RemoteListed { path: String, result: Result<Vec<RemoteEntry>, String> },
    LocalListed { path: PathBuf, result: Result<Vec<LocalEntry>, String> },
    RootProbed { serial: String, result: Result<RootInfo, String> },
    FeaturesLoaded { serial: String, features: HashSet<String> },
    MountsLoaded { result: Result<Vec<MountEntry>, String> },
    OpFinished { msg: String, refresh_remote: bool, refresh_local: bool, refresh_mounts: bool },
    EditorLoaded { path: String, result: Result<String, String> },
    EditorSaved { path: String, result: Result<(), String> },
    HashComputed { path: String, result: Result<String, String> },
    WirelessResult { msg: String },
    RemoteBListed { path: String, result: Result<Vec<RemoteEntry>, String> },
    StorageLoaded { local: Option<DiskSpace>, remote: Option<DiskSpace>, to_b: bool },
    PreviewLoaded { path: String, result: Result<PreviewKind, String> },
    AppsLoaded { result: Result<(String, String), String> },
    ModulesLoaded { result: Result<Vec<ModuleInfo>, String> },
    SearchDone { query: String, result: Result<Vec<String>, String> },
    ScreenshotSaved { result: Result<String, String> },
}

pub struct AdbDeckApp {
    config: AppConfig,
    _tracker: DeviceTracker,
    tracker_rx: Receiver<TrackerEvent>,
    devices: Vec<DeviceInfo>,
    active_serial: Option<String>,
    server_connected: bool,
    server_msg: String,

    features: HashSet<String>,
    root_mode: bool,
    root_state: RootPanelState,

    local_pane: LocalPane,
    remote_pane: RemotePane,
    remote_pane_b: RemotePane,
    local_disk: DiskSpace,
    remote_disk: DiskSpace,
    remote_disk_b: DiskSpace,
    preview: PreviewState,
    apps: AppsPanelState,
    batch_dlg: Option<BatchRenameDialog>,
    sync_dlg: Option<SyncDiffDialog>,
    search_dlg: Option<SearchDialog>,
    scrcpy_available: bool,
    engine: TransferEngine,
    terminal: TerminalPanel,
    logcat: LogcatPanel,

    bottom_open: bool,
    bottom_tab: BottomTab,
    bottom_height: f32,

    evt_tx: Sender<AppEvent>,
    evt_rx: Receiver<AppEvent>,

    status_toast: String,
    chmod_dlg: Option<ChmodDialog>,
    editor_dlg: Option<TextEditorDialog>,
    props_dlg: Option<PropertiesDialog>,
    input_prompt: Option<InputPrompt>,
    delete_confirm: Option<DeleteConfirm>,
    wireless_dlg: WirelessDialog,
    settings_dlg: SettingsDialog,
    pending_copy_move: Option<(String, bool)>,
    pending_copy_move_dest: String,
    was_active_transfer: bool,
    post_action: PostAction,
    pending_close_app: bool,
    shutting_down: bool,
}

impl AdbDeckApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = AppConfig::load();
        theme::install_fonts(&cc.egui_ctx);
        theme::apply_theme_and_style(&cc.egui_ctx, &config.theme, config.ui_scale);

        let (tracker_tx, tracker_rx) = unbounded();
        let tracker = DeviceTracker::start(
            config.socket_addr(),
            config.adb_path.clone(),
            tracker_tx,
        );

        let (evt_tx, evt_rx) = unbounded();
        let engine = TransferEngine::new(config.socket_addr(), config.socket_timeout_secs);
        let mut local_pane = LocalPane::new(&config.local_start_dir);
        local_pane.loading = true;
        spawn_local_list(local_pane.path.clone(), evt_tx.clone());
        let initial_local_disk = crate::adb::apps::local_disk_space(&local_pane.path);

        let settings_draft = config.clone();
        let term_max = config.terminal_max_lines;
        let log_max = config.logcat_max_lines;

        Self {
            config,
            _tracker: tracker,
            tracker_rx,
            devices: Vec::new(),
            active_serial: None,
            server_connected: false,
            server_msg: "Connecting to ADB server...".into(),
            features: HashSet::new(),
            root_mode: false,
            root_state: RootPanelState::default(),
            local_pane,
            remote_pane: RemotePane::new_with_id("/sdcard", "remote_file_table_a"),
            remote_pane_b: RemotePane::new_with_id("/sdcard", "remote_file_table_b"),
            local_disk: initial_local_disk,
            remote_disk: DiskSpace::default(),
            remote_disk_b: DiskSpace::default(),
            preview: PreviewState::default(),
            apps: AppsPanelState::default(),
            batch_dlg: None,
            sync_dlg: None,
            search_dlg: None,
            scrcpy_available: find_on_path(if cfg!(windows) { "scrcpy.exe" } else { "scrcpy" }).is_some(),
            engine,
            terminal: TerminalPanel::new(term_max),
            logcat: LogcatPanel::new(log_max),
            bottom_open: true,
            bottom_tab: BottomTab::Transfers,
            bottom_height: 240.0,
            evt_tx,
            evt_rx,
            status_toast: "Ready".into(),
            chmod_dlg: None,
            editor_dlg: None,
            props_dlg: None,
            input_prompt: None,
            delete_confirm: None,
            wireless_dlg: WirelessDialog::default(),
            settings_dlg: SettingsDialog {
                open: false,
                draft: settings_draft,
            },
            pending_copy_move: None,
            pending_copy_move_dest: String::new(),
            was_active_transfer: false,
            post_action: PostAction::None,
            pending_close_app: false,
            shutting_down: false,
        }
    }

    fn client(&self) -> AdbClient {
        AdbClient::new(self.config.socket_addr(), self.config.socket_timeout_secs)
    }

    fn use_v2_sync(&self) -> bool {
        self.features.is_empty() || self.features.contains("ls_v2") || self.features.contains("stat_v2")
    }

    fn prefer_shell_v2(&self) -> bool {
        self.features.is_empty() || self.features.contains("shell_v2")
    }

    fn dark_mode(&self) -> bool {
        self.config.theme.is_dark()
    }

    fn active_device_online(&self) -> bool {
        self.active_serial
            .as_ref()
            .and_then(|s| self.devices.iter().find(|d| &d.serial == s))
            .map(|d| d.state.is_online())
            .unwrap_or(false)
    }

    fn select_device(&mut self, serial: String) {
        if self.active_serial.as_deref() == Some(serial.as_str()) {
            return;
        }
        self.active_serial = Some(serial.clone());
        self.features.clear();
        self.root_state.info = RootInfo::default();
        self.root_state.mounts.clear();
        self.root_mode = false;
        self.remote_pane.entries.clear();
        self.remote_pane.selected.clear();
        self.remote_pane.error = None;
        self.remote_pane_b.entries.clear();
        self.remote_pane_b.selected.clear();
        self.remote_pane_b.error = None;
        self.probe_active_device();
        self.refresh_remote();
        if self.config.dual_remote {
            self.refresh_remote_b();
        }
    }

    fn probe_active_device(&self) {
        let Some(serial) = self.active_serial.clone() else { return };
        let client = self.client();
        let tx = self.evt_tx.clone();
        thread::spawn(move || {
            if let Ok(feats) = client.host_features(&serial) {
                let _ = tx.send(AppEvent::FeaturesLoaded {
                    serial: serial.clone(),
                    features: feats,
                });
            }
            let res = probe_root(&client, &serial).map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::RootProbed { serial, result: res });
        });
    }

    fn refresh_remote(&mut self) {
        let Some(serial) = self.active_serial.clone() else { return };
        if !self.active_device_online() {
            return;
        }
        self.remote_pane.loading = true;
        self.remote_pane.error = None;
        let path = self.remote_pane.path.clone();
        let client = self.client();
        let use_root = self.root_mode;
        let adbd_root = self.root_state.info.adbd_is_root;
        let use_v2 = self.use_v2_sync();
        let tx = self.evt_tx.clone();

        thread::spawn(move || {
            let res = if use_root {
                let root = RootSession::new(client, serial, adbd_root);
                list_dir_root(&root, &path).map_err(|e| e.to_string())
            } else {
                match SyncClient::connect(&client, &serial) {
                    Ok(mut sync) => {
                        let r = sync.list_dir(&path, use_v2).map_err(|e| e.to_string());
                        sync.quit();
                        r
                    }
                    Err(e) => Err(e.to_string()),
                }
            };
            let _ = tx.send(AppEvent::RemoteListed { path, result: res });
        });
        self.spawn_remote_storage(self.remote_pane.path.clone(), false);
    }

    fn refresh_local(&mut self) {
        self.local_pane.loading = true;
        self.local_pane.error = None;
        self.local_disk = local_disk_space(&self.local_pane.path);
        spawn_local_list(self.local_pane.path.clone(), self.evt_tx.clone());
    }

    fn spawn_remote_storage(&self, path: String, target_b: bool) {
        let Some(serial) = self.active_serial.clone() else { return };
        let client = self.client();
        let use_root = self.root_mode;
        let adbd_root = self.root_state.info.adbd_is_root;
        let tx = self.evt_tx.clone();
        thread::spawn(move || {
            let space = if use_root {
                let r = RootSession::new(client, serial, adbd_root);
                crate::adb::apps::remote_df_root(&r, &path).unwrap_or_default()
            } else {
                crate::adb::apps::remote_df(&client, &serial, &path).unwrap_or_default()
            };
            let _ = tx.send(AppEvent::StorageLoaded { local: None, remote: Some(space), to_b: target_b });
        });
    }

    fn refresh_remote_b(&mut self) {
        let Some(serial) = self.active_serial.clone() else { return };
        if !self.active_device_online() {
            return;
        }
        self.remote_pane_b.loading = true;
        self.remote_pane_b.error = None;
        let path = self.remote_pane_b.path.clone();
        let client = self.client();
        let use_root = self.root_mode;
        let adbd_root = self.root_state.info.adbd_is_root;
        let use_v2 = self.use_v2_sync();
        let tx = self.evt_tx.clone();
        thread::spawn(move || {
            let res = if use_root {
                let root = RootSession::new(client, serial, adbd_root);
                list_dir_root(&root, &path).map_err(|e| e.to_string())
            } else {
                match SyncClient::connect(&client, &serial) {
                    Ok(mut sync) => {
                        let r = sync.list_dir(&path, use_v2).map_err(|e| e.to_string());
                        sync.quit();
                        r
                    }
                    Err(e) => Err(e.to_string()),
                }
            };
            let _ = tx.send(AppEvent::RemoteBListed { path, result: res });
        });
        self.spawn_remote_storage(self.remote_pane_b.path.clone(), true);
    }

    fn refresh_mounts(&mut self) {
        let Some(serial) = self.active_serial.clone() else { return };
        let client = self.client();
        let tx = self.evt_tx.clone();
        thread::spawn(move || {
            let res = list_mounts(&client, &serial).map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::MountsLoaded { result: res });
        });
    }

    fn enqueue_push(&mut self, sources: Vec<String>) {
        let Some(serial) = self.active_serial.clone() else {
            self.status_toast = "No Android device connected".into();
            return;
        };
        if sources.is_empty() {
            return;
        }
        self.bottom_open = true;
        self.bottom_tab = BottomTab::Transfers;
        self.engine.enqueue(EnqueueRequest {
            serial,
            direction: TransferDirection::Push,
            sources,
            dest_dir: self.remote_pane.path.clone(),
            use_root: self.root_mode,
            adbd_is_root: self.root_state.info.adbd_is_root,
            use_v2_sync: self.use_v2_sync(),
            conflict_policy: self.config.default_conflict_policy.clone(),
            io_buffer_kib: self.config.io_buffer_kib,
            concurrency: self.config.transfer_concurrency,
            tar_turbo_enabled: self.config.tar_turbo_enabled,
            tar_turbo_min_files: self.config.tar_turbo_min_files,
            tar_turbo_max_avg_kib: self.config.tar_turbo_max_avg_kib,
            auto_verify_sha256: self.config.auto_verify_sha256,
            bandwidth_limit_mibs: self.config.bandwidth_limit_mibs,
        });
        self.status_toast = "Queued push transfer".into();
    }

    fn enqueue_pull(&mut self, sources: Vec<String>) {
        let Some(serial) = self.active_serial.clone() else { return };
        if sources.is_empty() {
            return;
        }
        self.bottom_open = true;
        self.bottom_tab = BottomTab::Transfers;
        self.engine.enqueue(EnqueueRequest {
            serial,
            direction: TransferDirection::Pull,
            sources,
            dest_dir: self.local_pane.path.to_string_lossy().to_string(),
            use_root: self.root_mode,
            adbd_is_root: self.root_state.info.adbd_is_root,
            use_v2_sync: self.use_v2_sync(),
            conflict_policy: self.config.default_conflict_policy.clone(),
            io_buffer_kib: self.config.io_buffer_kib,
            concurrency: self.config.transfer_concurrency,
            tar_turbo_enabled: false,
            tar_turbo_min_files: self.config.tar_turbo_min_files,
            tar_turbo_max_avg_kib: self.config.tar_turbo_max_avg_kib,
            auto_verify_sha256: self.config.auto_verify_sha256,
            bandwidth_limit_mibs: self.config.bandwidth_limit_mibs,
        });
        self.status_toast = "Queued pull transfer".into();
    }

    fn install_apk(&mut self, apk_path: PathBuf) {
        let Some(serial) = self.active_serial.clone() else {
            self.status_toast = "No device selected".into();
            return;
        };
        let Some(adb) = find_adb_executable(&self.config.adb_path) else {
            self.status_toast = "adb.exe not found".into();
            return;
        };
        self.status_toast = format!("Installing {}...", apk_path.display());
        let tx = self.evt_tx.clone();
        thread::spawn(move || {
            let p_str = apk_path.to_string_lossy().to_string();
            let msg = match run_adb_cli(&adb, &["-s", &serial, "install", "-r", &p_str]) {
                Ok(o) => format!("APK install ok: {o}"),
                Err(e) => format!("APK install failed: {e}"),
            };
            let _ = tx.send(AppEvent::OpFinished {
                msg,
                refresh_remote: false,
                refresh_local: false,
                refresh_mounts: false,
            });
        });
    }

    fn poll_events(&mut self) -> bool {
        let mut dirty = false;

        while let Ok(ev) = self.tracker_rx.try_recv() {
            dirty = true;
            match ev {
                TrackerEvent::ServerStatus { connected, message } => {
                    self.server_connected = connected;
                    self.server_msg = message;
                }
                TrackerEvent::DevicesUpdated(list) => {
                    self.devices = list;
                    let still_valid = self
                        .active_serial
                        .as_ref()
                        .map(|s| self.devices.iter().any(|d| &d.serial == s && d.state.is_online()))
                        .unwrap_or(false);
                    if !still_valid {
                        if let Some(first) = self.devices.iter().find(|d| d.state.is_online()) {
                            let s = first.serial.clone();
                            self.select_device(s);
                        } else if self.devices.is_empty() {
                            self.active_serial = None;
                            self.remote_pane.entries.clear();
                        }
                    }
                }
            }
        }

        while let Ok(ev) = self.evt_rx.try_recv() {
            dirty = true;
            match ev {
                AppEvent::RemoteListed { path, result } => {
                    if path == self.remote_pane.path {
                        self.remote_pane.loading = false;
                        match result {
                            Ok(entries) => {
                                self.remote_pane.entries = entries;
                                self.remote_pane.sort_entries();
                                self.remote_pane.error = None;
                                self.remote_pane.selected.clear();
                            }
                            Err(e) => {
                                self.remote_pane.error = Some(e);
                            }
                        }
                    }
                }
                AppEvent::LocalListed { path, result } => {
                    if path == self.local_pane.path {
                        self.local_pane.loading = false;
                        match result {
                            Ok(entries) => {
                                self.local_pane.entries = entries;
                                self.local_pane.sort_entries();
                                self.local_pane.error = None;
                                self.local_pane.selected.clear();
                            }
                            Err(e) => {
                                self.local_pane.error = Some(e);
                            }
                        }
                    }
                }
                AppEvent::RootProbed { serial, result } => {
                    if self.active_serial.as_deref() == Some(serial.as_str()) {
                        match result {
                            Ok(info) => {
                                self.root_state.status_msg =
                                    format!("Probe complete: {}", info.kind.label());
                                self.root_state.info = info;
                            }
                            Err(e) => {
                                self.root_state.status_msg = format!("Probe failed: {e}");
                            }
                        }
                    }
                }
                AppEvent::FeaturesLoaded { serial, features } => {
                    if self.active_serial.as_deref() == Some(serial.as_str()) {
                        self.features = features;
                    }
                }
                AppEvent::MountsLoaded { result } => match result {
                    Ok(m) => self.root_state.mounts = m,
                    Err(e) => self.root_state.status_msg = format!("Mounts error: {e}"),
                },
                AppEvent::OpFinished {
                    msg,
                    refresh_remote,
                    refresh_local,
                    refresh_mounts,
                } => {
                    let lower = msg.to_ascii_lowercase();
                    let is_file_op = lower.contains("delete")
                        || lower.contains("copy")
                        || lower.contains("move");
                    self.status_toast = msg.clone();
                    self.root_state.status_msg = msg;
                    if refresh_remote {
                        self.refresh_remote();
                    }
                    if refresh_local {
                        self.refresh_local();
                    }
                    if refresh_mounts {
                        self.refresh_mounts();
                    }
                    if is_file_op {
                        self.on_file_op_completed();
                    }
                }
                AppEvent::EditorLoaded { path, result } => match result {
                    Ok(content) => {
                        self.editor_dlg = Some(TextEditorDialog {
                            remote_path: path,
                            original: content.clone(),
                            content,
                            saving: false,
                            error: None,
                        });
                    }
                    Err(e) => {
                        self.status_toast = format!("Failed to open file: {e}");
                    }
                },
                AppEvent::EditorSaved { path, result } => {
                    if let Some(dlg) = self.editor_dlg.as_mut() {
                        if dlg.remote_path == path {
                            dlg.saving = false;
                            match result {
                                Ok(()) => {
                                    dlg.original = dlg.content.clone();
                                    dlg.error = None;
                                    self.status_toast = format!("Saved {path}");
                                    self.refresh_remote();
                                }
                                Err(e) => dlg.error = Some(e),
                            }
                        }
                    }
                }
                AppEvent::HashComputed { path, result } => {
                    if let Some(dlg) = self.props_dlg.as_mut() {
                        if dlg.path == path {
                            dlg.hashing = false;
                            match result {
                                Ok(h) => dlg.sha256 = Some(h),
                                Err(e) => dlg.sha256 = Some(format!("Error: {e}")),
                            }
                        }
                    }
                }
                AppEvent::WirelessResult { msg } => {
                    self.wireless_dlg.status = msg.clone();
                    self.status_toast = msg;
                }
                AppEvent::RemoteBListed { path, result } => {
                    if path == self.remote_pane_b.path {
                        self.remote_pane_b.loading = false;
                        match result {
                            Ok(entries) => {
                                self.remote_pane_b.entries = entries;
                                self.remote_pane_b.sort_entries();
                                self.remote_pane_b.error = None;
                                self.remote_pane_b.selected.clear();
                            }
                            Err(e) => self.remote_pane_b.error = Some(e),
                        }
                    }
                }
                AppEvent::StorageLoaded { local, remote, to_b } => {
                    if let Some(l) = local {
                        self.local_disk = l;
                    }
                    if let Some(r) = remote {
                        if to_b {
                            self.remote_disk_b = r;
                        } else {
                            self.remote_disk = r;
                        }
                    }
                }
                AppEvent::PreviewLoaded { path, result } => {
                    self.preview.set_result(&path, result);
                }
                AppEvent::AppsLoaded { result } => {
                    self.apps.loading = false;
                    match result {
                        Ok((all, sys)) => {
                            self.apps.apply_outputs(&all, &sys);
                            self.apps.status = format!("Loaded {} packages", self.apps.packages.len());
                        }
                        Err(e) => self.apps.status = format!("Load failed: {e}"),
                    }
                }
                AppEvent::ModulesLoaded { result } => match result {
                    Ok(list) => {
                        self.root_state.modules = list;
                        self.root_state.modules_loaded = true;
                        self.root_state.status_msg = format!("Loaded {} root module(s)", self.root_state.modules.len());
                    }
                    Err(e) => self.root_state.status_msg = format!("Modules error: {e}"),
                },
                AppEvent::SearchDone { query, result } => {
                    if let Some(dlg) = self.search_dlg.as_mut() {
                        if dlg.query == query {
                            dlg.searching = false;
                            match result {
                                Ok(res) => dlg.results = res,
                                Err(e) => dlg.error = Some(e),
                            }
                        }
                    }
                }
                AppEvent::ScreenshotSaved { result } => {
                    self.status_toast = match result {
                        Ok(p) => format!("Screenshot saved: {p}"),
                        Err(e) => format!("Screenshot failed: {e}"),
                    };
                }
            }
        }

        if self.terminal.poll() {
            dirty = true;
        }
        if self.logcat.poll() {
            dirty = true;
        }

        let active_now = self.engine.has_activity();
        if self.was_active_transfer && !active_now {
            // Auto-refresh panes once a batch finishes cleanly.
            self.refresh_remote();
            self.refresh_local();
            self.on_file_op_completed();
            dirty = true;
        }
        self.was_active_transfer = active_now;
        dirty
    }

    fn on_file_op_completed(&mut self) {
        play_fx(SoundFx::TaskDone, self.config.audio_fx_enabled);
        let action = std::mem::take(&mut self.post_action);
        match action {
            PostAction::None => {}
            PostAction::CloseApp => {
                self.pending_close_app = true;
            }
            PostAction::SleepOs | PostAction::ShutdownOs => {
                self.status_toast = format!("Running post-action: {}", action.label());
                execute_os_power_action(action);
            }
        }
    }

    fn handle_local_action(&mut self, act: LocalAction) {
        match act {
            LocalAction::Navigate(p) => {
                if p.is_dir() {
                    play_fx(SoundFx::FolderOpen, self.config.audio_fx_enabled);
                    self.local_pane.path = p.clone();
                    self.local_pane.path_input = p.to_string_lossy().to_string();
                    self.local_pane.note_navigated(&p);
                    self.refresh_local();
                } else {
                    self.local_pane.error = Some(format!("Not a directory: {}", p.display()));
                }
            }
            LocalAction::Refresh => self.refresh_local(),
            LocalAction::PushSelected(paths) => self.enqueue_push(paths),
            LocalAction::NewFolder => {
                self.input_prompt = Some(InputPrompt {
                    title: "New Folder (PC)".into(),
                    label: "Folder name:".into(),
                    value: String::new(),
                    kind: InputPromptKind::LocalMkdir(self.local_pane.path.to_string_lossy().to_string()),
                });
            }
            LocalAction::Rename(path, current) => {
                self.input_prompt = Some(InputPrompt {
                    title: "Rename (PC)".into(),
                    label: "New name:".into(),
                    value: current,
                    kind: InputPromptKind::LocalRename(path.to_string_lossy().to_string()),
                });
            }
            LocalAction::Delete(paths) => {
                self.delete_confirm = Some(DeleteConfirm {
                    is_remote: false,
                    targets: paths.into_iter().map(|p| p.to_string_lossy().to_string()).collect(),
                    protected_warning: false,
                });
            }
            LocalAction::Properties(e) => {
                self.props_dlg = Some(PropertiesDialog {
                    name: e.name,
                    path: e.path.to_string_lossy().to_string(),
                    size: e.size,
                    mode: 0,
                    owner: "-".into(),
                    symlink_target: None,
                    sha256: None,
                    hashing: false,
                    is_remote: false,
                });
            }
            LocalAction::InstallApk(p) => self.install_apk(p),
            LocalAction::Preview(ent) => {
                self.preview.open = true;
                let p = ent.path.clone();
                self.preview.start_loading(p.to_string_lossy().to_string(), ent.name.clone());
                let tx = self.evt_tx.clone();
                thread::spawn(move || {
                    let key = p.to_string_lossy().to_string();
                    let res = load_preview_local(&p);
                    let _ = tx.send(AppEvent::PreviewLoaded { path: key, result: res });
                });
            }
            LocalAction::BatchRename(paths) => {
                let base_dir = self.local_pane.path.to_string_lossy().to_string();
                let items: Vec<(String, String)> = paths
                    .into_iter()
                    .map(|p| {
                        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        (p.to_string_lossy().to_string(), name)
                    })
                    .collect();
                self.batch_dlg = Some(BatchRenameDialog::new(false, base_dir, items));
            }
        }
    }

    fn handle_remote_action(&mut self, act: RemoteAction) {
        match act {
            RemoteAction::Navigate(path) => {
                play_fx(SoundFx::FolderOpen, self.config.audio_fx_enabled);
                self.remote_pane.path = path.clone();
                self.remote_pane.path_input = path.clone();
                self.remote_pane.note_navigated(&path);
                self.refresh_remote();
            }
            RemoteAction::Refresh => self.refresh_remote(),
            RemoteAction::PullSelected(paths) => self.enqueue_pull(paths),
            RemoteAction::PushPicker => {
                if let Some(files) = rfd::FileDialog::new().pick_files() {
                    let paths = files.into_iter().map(|p| p.to_string_lossy().to_string()).collect();
                    self.enqueue_push(paths);
                }
            }
            RemoteAction::NewFolder => {
                self.input_prompt = Some(InputPrompt {
                    title: "New Folder (Android)".into(),
                    label: "Folder name:".into(),
                    value: String::new(),
                    kind: InputPromptKind::RemoteMkdir(self.remote_pane.path.clone()),
                });
            }
            RemoteAction::NewFile => {
                self.input_prompt = Some(InputPrompt {
                    title: "New Empty File (Android)".into(),
                    label: "File name:".into(),
                    value: String::new(),
                    kind: InputPromptKind::RemoteNewFile(self.remote_pane.path.clone()),
                });
            }
            RemoteAction::Rename(path, current) => {
                self.input_prompt = Some(InputPrompt {
                    title: "Rename (Android)".into(),
                    label: "New name:".into(),
                    value: current,
                    kind: InputPromptKind::RemoteRename(path),
                });
            }
            RemoteAction::Delete(targets) => {
                let protected = targets.iter().any(|p| is_protected_path(p));
                self.delete_confirm = Some(DeleteConfirm {
                    is_remote: true,
                    targets,
                    protected_warning: protected,
                });
            }
            RemoteAction::Chmod(ent) => {
                let owner = match (&ent.owner_name, &ent.group_name) {
                    (Some(u), Some(g)) => format!("{u}:{g}"),
                    _ => format!("{}:{}", ent.uid, ent.gid),
                };
                self.chmod_dlg = Some(ChmodDialog::new(ent.path, ent.mode, owner));
            }
            RemoteAction::Edit(ent) => {
                let Some(serial) = self.active_serial.clone() else { return };
                let client = self.client();
                let use_root = self.root_mode;
                let adbd_root = self.root_state.info.adbd_is_root;
                let path = ent.path;
                let tx = self.evt_tx.clone();
                self.status_toast = format!("Loading {path}...");
                thread::spawn(move || {
                    let res = if use_root {
                        let r = RootSession::new(client.clone(), serial.clone(), adbd_root);
                        read_remote_text(&client, &serial, Some(&r), &path, 2 * 1024 * 1024)
                    } else {
                        read_remote_text(&client, &serial, None, &path, 2 * 1024 * 1024)
                    }
                    .map_err(|e| e.to_string());
                    let _ = tx.send(AppEvent::EditorLoaded { path, result: res });
                });
            }
            RemoteAction::Properties(ent) => {
                let owner = match (&ent.owner_name, &ent.group_name) {
                    (Some(u), Some(g)) => format!("{u}:{g}"),
                    _ => format!("{}:{}", ent.uid, ent.gid),
                };
                self.props_dlg = Some(PropertiesDialog {
                    name: ent.name,
                    path: ent.path,
                    size: ent.size,
                    mode: ent.mode,
                    owner,
                    symlink_target: ent.symlink_target,
                    sha256: None,
                    hashing: false,
                    is_remote: true,
                });
            }
            RemoteAction::CopyPath(p) => {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(p.clone());
                    self.status_toast = format!("Copied: {p}");
                }
            }
            RemoteAction::CopyOrMoveOnDevice { src, is_move } => {
                self.pending_copy_move_dest = src.clone();
                self.pending_copy_move = Some((src, is_move));
            }
            RemoteAction::Preview(ent) => {
                let Some(serial) = self.active_serial.clone() else { return };
                self.preview.open = true;
                self.preview.start_loading(ent.path.clone(), ent.name.clone());
                let client = self.client();
                let use_root = self.root_mode;
                let adbd_root = self.root_state.info.adbd_is_root;
                let tx = self.evt_tx.clone();
                let path = ent.path.clone();
                let size = ent.size;
                thread::spawn(move || {
                    let cancel = std::sync::atomic::AtomicBool::new(false);
                    let paused = std::sync::atomic::AtomicBool::new(false);
                    let res = if use_root {
                        let root = RootSession::new(client.clone(), serial.clone(), adbd_root);
                        load_preview_remote(&client, &serial, Some(&root), adbd_root, &path, size, &cancel, &paused)
                    } else {
                        load_preview_remote(&client, &serial, None, adbd_root, &path, size, &cancel, &paused)
                    };
                    let _ = tx.send(AppEvent::PreviewLoaded { path, result: res });
                });
            }
            RemoteAction::BatchRename(paths) => {
                let mut base_dir = self.remote_pane.path.clone();
                let items: Vec<(String, String)> = paths
                    .into_iter()
                    .map(|p| {
                        let name = crate::adb::file_name_remote(&p).to_string();
                        if base_dir.is_empty() {
                            base_dir = crate::adb::parent_remote(&p);
                        }
                        (p, name)
                    })
                    .collect();
                self.batch_dlg = Some(BatchRenameDialog::new(true, base_dir, items));
            }
            RemoteAction::GlobalSearch => {
                self.search_dlg = Some(SearchDialog::new(self.remote_pane.path.clone()));
            }
            RemoteAction::SyncFolder => {
                let local: Vec<(String, u64, i64, String)> = self
                    .local_pane
                    .entries
                    .iter()
                    .filter(|e| !e.is_dir)
                    .map(|e| (e.name.clone(), e.size, e.mtime, e.path.to_string_lossy().to_string()))
                    .collect();
                let remote: Vec<(String, u64, i64, String)> = self
                    .remote_pane
                    .entries
                    .iter()
                    .filter(|e| !e.is_dir && !e.is_symlink)
                    .map(|e| (e.name.clone(), e.size, e.mtime, e.path.clone()))
                    .collect();
                let items = classify_folder_diff(&local, &remote);
                self.sync_dlg = Some(SyncDiffDialog::new(
                    self.local_pane.path.to_string_lossy().to_string(),
                    self.remote_pane.path.clone(),
                    items,
                ));
            }
        }
    }

    fn handle_remote_b_action(&mut self, act: RemoteAction) {
        match act {
            RemoteAction::Navigate(path) => {
                play_fx(SoundFx::FolderOpen, self.config.audio_fx_enabled);
                self.remote_pane_b.path = path.clone();
                self.remote_pane_b.path_input = path.clone();
                self.remote_pane_b.note_navigated(&path);
                self.refresh_remote_b();
            }
            RemoteAction::Refresh => self.refresh_remote_b(),
            RemoteAction::PullSelected(paths) => self.enqueue_pull(paths),
            RemoteAction::Delete(targets) => {
                let args = targets
                    .iter()
                    .map(|p| shell_quote(p))
                    .collect::<Vec<_>>()
                    .join(" ");
                self.execute_remote_shell_op(format!("rm -rf -- {args}"), "delete".into(), true);
                self.refresh_remote_b();
            }
            RemoteAction::NewFolder => {
                self.input_prompt = Some(InputPrompt {
                    title: "New Folder (Remote B)".into(),
                    label: "Folder name:".into(),
                    value: String::new(),
                    kind: InputPromptKind::RemoteMkdir(self.remote_pane_b.path.clone()),
                });
            }
            _ => {}
        }
    }

    fn load_apps(&self) {
        let Some(serial) = self.active_serial.clone() else { return };
        let client = self.client();
        let tx = self.evt_tx.clone();
        thread::spawn(move || {
            let result = (|| -> Result<(String, String), String> {
                let all = client
                    .shell_exec(&serial, "pm list packages -f", 4 * 1024 * 1024)
                    .map_err(|e| e.to_string())?;
                let sys = client
                    .shell_exec(&serial, "pm list packages -s", 2 * 1024 * 1024)
                    .map_err(|e| e.to_string())?;
                Ok((all, sys))
            })();
            let _ = tx.send(AppEvent::AppsLoaded { result });
        });
    }

    fn handle_apps_action(&mut self, act: AppsAction) {
        match act {
            AppsAction::Load => self.load_apps(),
            AppsAction::ExtractApk { package, apk_path } => {
                self.status_toast = format!("Extracting {package}...");
                self.enqueue_pull(vec![apk_path]);
            }
            AppsAction::ForceStop(pkg) => {
                self.apps.status = format!("Force-stopping {pkg}");
                self.execute_remote_shell_op(
                    format!("am force-stop {}", shell_quote(&pkg)),
                    format!("force-stop {pkg}"),
                    false,
                );
            }
            AppsAction::ClearData(pkg) => {
                self.apps.status = format!("Clearing {pkg}");
                self.execute_remote_shell_op(
                    format!("pm clear {}", shell_quote(&pkg)),
                    format!("clear {pkg}"),
                    false,
                );
            }
            AppsAction::SetEnabled { package, enable } => {
                let cmd = if enable {
                    format!("pm enable {}", shell_quote(&package))
                } else {
                    format!("pm disable-user --user 0 {}", shell_quote(&package))
                };
                self.execute_remote_shell_op(cmd, format!("{} {package}", if enable { "enable" } else { "disable" }), false);
            }
            AppsAction::Uninstall { package, is_system } => {
                let cmd = if is_system {
                    format!("pm uninstall --user 0 {}", shell_quote(&package))
                } else {
                    format!("pm uninstall {}", shell_quote(&package))
                };
                self.execute_remote_shell_op(cmd, format!("uninstall {package}"), false);
            }
            AppsAction::BackupDataRoot(pkg) => {
                let Some(serial) = self.active_serial.clone() else { return };
                let client = self.client();
                let adbd_root = self.root_state.info.adbd_is_root;
                let tx = self.evt_tx.clone();
                let out_path = format!("/data/local/tmp/{}_backup.tgz", pkg.replace(['/', ' '], "_"));
                let cmd = format!(
                    "tar -czf {} -C /data/data {} 2>&1",
                    shell_quote(&out_path),
                    shell_quote(&pkg)
                );
                self.apps.status = format!("Backing up {pkg} (root tar)...");
                thread::spawn(move || {
                    let root = RootSession::new(client, serial, adbd_root);
                    let msg = match root.exec(&cmd, 8192) {
                        Ok((_, 0)) => format!("Backup written: {out_path}"),
                        Ok((out, rc)) => format!("Backup failed (exit {rc}): {out}"),
                        Err(e) => format!("Backup error: {e}"),
                    };
                    let _ = tx.send(AppEvent::OpFinished {
                        msg,
                        refresh_remote: false,
                        refresh_local: false,
                        refresh_mounts: false,
                    });
                });
            }
        }
    }

    fn execute_remote_shell_op(&self, cmd: String, label: String, refresh_remote: bool) {
        let Some(serial) = self.active_serial.clone() else { return };
        let client = self.client();
        let use_root = self.root_mode;
        let adbd_root = self.root_state.info.adbd_is_root;
        let tx = self.evt_tx.clone();
        thread::spawn(move || {
            let msg = if use_root {
                let r = RootSession::new(client, serial, adbd_root);
                match r.exec(&cmd, 8192) {
                    Ok((_, 0)) => format!("{label} ok"),
                    Ok((out, rc)) => format!("{label} failed (exit {rc}): {out}"),
                    Err(e) => format!("{label} error: {e}"),
                }
            } else {
                match client.shell_exec(&serial, &format!("{cmd} 2>&1; echo __RC__=$?"), 8192) {
                    Ok(out) => {
                        if out.contains("__RC__=0") {
                            format!("{label} ok")
                        } else {
                            format!("{label} failed: {}", out.replace("__RC__=", "exit "))
                        }
                    }
                    Err(e) => format!("{label} error: {e}"),
                }
            };
            let _ = tx.send(AppEvent::OpFinished {
                msg,
                refresh_remote,
                refresh_local: false,
                refresh_mounts: false,
            });
        });
    }

    fn handle_root_panel_action(&mut self, act: RootPanelAction) {
        let Some(serial) = self.active_serial.clone() else { return };
        let client = self.client();
        let tx = self.evt_tx.clone();
        match act {
            RootPanelAction::ProbeRoot => self.probe_active_device(),
            RootPanelAction::RefreshMounts => self.refresh_mounts(),
            RootPanelAction::ToggleAdbdRoot(enable) => {
                thread::spawn(move || {
                    let msg = match client.set_adbd_root(&serial, enable) {
                        Ok(o) => if o.is_empty() { "adbd restarted".into() } else { o },
                        Err(e) => format!("adb root error: {e}"),
                    };
                    let _ = tx.send(AppEvent::OpFinished {
                        msg,
                        refresh_remote: false,
                        refresh_local: false,
                        refresh_mounts: false,
                    });
                });
            }
            RootPanelAction::Remount { mount_point, rw } => {
                let adbd_root = self.root_state.info.adbd_is_root;
                thread::spawn(move || {
                    let root = RootSession::new(client, serial, adbd_root);
                    let msg = match remount_partition(&root, &mount_point, rw) {
                        Ok(m) => m,
                        Err(e) => e.to_string(),
                    };
                    let _ = tx.send(AppEvent::OpFinished {
                        msg,
                        refresh_remote: false,
                        refresh_local: false,
                        refresh_mounts: true,
                    });
                });
            }
            RootPanelAction::SetSelinux(enforcing) => {
                let adbd_root = self.root_state.info.adbd_is_root;
                thread::spawn(move || {
                    let root = RootSession::new(client, serial, adbd_root);
                    let msg = match set_selinux_enforcing(&root, enforcing) {
                        Ok(mode) => format!("SELinux is now: {mode}"),
                        Err(e) => e.to_string(),
                    };
                    let _ = tx.send(AppEvent::OpFinished {
                        msg,
                        refresh_remote: false,
                        refresh_local: false,
                        refresh_mounts: false,
                    });
                });
            }
            RootPanelAction::Reboot(target) => {
                thread::spawn(move || {
                    let msg = match client.reboot(&serial, &target) {
                        Ok(()) => format!("Rebooting ({})...", if target.is_empty() { "system" } else { &target }),
                        Err(e) => format!("Reboot failed: {e}"),
                    };
                    let _ = tx.send(AppEvent::OpFinished {
                        msg,
                        refresh_remote: false,
                        refresh_local: false,
                        refresh_mounts: false,
                    });
                });
            }
            RootPanelAction::LoadModules => {
                let adbd_root = self.root_state.info.adbd_is_root;
                thread::spawn(move || {
                    let root = RootSession::new(client, serial, adbd_root);
                    let list = list_root_modules(&root);
                    let _ = tx.send(AppEvent::ModulesLoaded { result: Ok(list) });
                });
            }
            RootPanelAction::ToggleModule { path, disable } => {
                let adbd_root = self.root_state.info.adbd_is_root;
                let tx2 = tx.clone();
                thread::spawn(move || {
                    let root = RootSession::new(client, serial, adbd_root);
                    match set_module_disabled(&root, &path, disable) {
                        Ok(_) => {
                            let list = list_root_modules(&root);
                            let _ = tx2.send(AppEvent::ModulesLoaded { result: Ok(list) });
                        }
                        Err(e) => {
                            let _ = tx2.send(AppEvent::ModulesLoaded { result: Err(e.to_string()) });
                        }
                    }
                });
                let _ = &tx;
            }
            RootPanelAction::InstallModuleZip(local_zip) => {
                let adbd_root = self.root_state.info.adbd_is_root;
                self.root_state.status_msg = "Installing module zip...".into();
                thread::spawn(move || {
                    let remote_zip = format!(
                        "/data/local/tmp/adbdeck_module_{}.zip",
                        uuid::Uuid::new_v4().simple()
                    );
                    let cancel = std::sync::atomic::AtomicBool::new(false);
                    let paused = std::sync::atomic::AtomicBool::new(false);
                    let push_res = (|| -> Result<(), String> {
                        let mut sync = SyncClient::connect(&client, &serial).map_err(|e| e.to_string())?;
                        let r = sync
                            .push_file(
                                &PathBuf::from(&local_zip),
                                &remote_zip,
                                0o100644,
                                65_536,
                                &cancel,
                                &paused,
                                |_| {},
                            )
                            .map(|_| ())
                            .map_err(|e| e.to_string());
                        sync.quit();
                        r
                    })();
                    let msg = match push_res {
                        Err(e) => format!("Module push failed: {e}"),
                        Ok(()) => {
                            let root = RootSession::new(client, serial, adbd_root);
                            let q = shell_quote(&remote_zip);
                            let cmd = format!(
                                "if command -v magisk >/dev/null 2>&1; then magisk --install-module {q};                                  elif command -v ksud >/dev/null 2>&1; then ksud module install {q};                                  elif [ -x /data/adb/apd ]; then /data/adb/apd module install {q};                                  elif command -v apd >/dev/null 2>&1; then apd module install {q};                                  else echo 'no supported root module installer found'; exit 127; fi; rc=$?; rm -f {q}; exit $rc"
                            );
                            match root.exec(&cmd, 64 * 1024) {
                                Ok((out, 0)) => format!("Module installed: {}", out.trim()),
                                Ok((out, rc)) => format!("Module install failed (exit {rc}): {}", out.trim()),
                                Err(e) => format!("Module install error: {e}"),
                            }
                        }
                    };
                    let _ = tx.send(AppEvent::OpFinished {
                        msg,
                        refresh_remote: false,
                        refresh_local: false,
                        refresh_mounts: false,
                    });
                });
            }
        }
    }

    fn take_screenshot(&mut self) {
        let Some(serial) = self.active_serial.clone() else {
            self.status_toast = "No Android device connected".into();
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("screenshot.png")
            .add_filter("PNG Image", &["png"])
            .save_file()
        else {
            return;
        };
        let client = self.client();
        let tx = self.evt_tx.clone();
        self.status_toast = "Capturing screenshot...".into();
        thread::spawn(move || {
            let result = (|| -> Result<String, String> {
                let mut s = client.connect_transport(&serial).map_err(|e| e.to_string())?;
                crate::adb::protocol::send_command(&mut s, "exec-out:screencap -p")
                    .map_err(|e| e.to_string())?;
                let mut buf = Vec::new();
                use std::io::Read;
                s.read_to_end(&mut buf).map_err(|e| e.to_string())?;
                if buf.is_empty() {
                    return Err("empty screenshot stream".into());
                }
                std::fs::write(&path, &buf).map_err(|e| e.to_string())?;
                Ok(path.to_string_lossy().to_string())
            })();
            let _ = tx.send(AppEvent::ScreenshotSaved { result });
        });
    }

    fn launch_scrcpy(&mut self) {
        let Some(serial) = self.active_serial.clone() else {
            self.status_toast = "No Android device connected".into();
            return;
        };
        let scrcpy_bin = if cfg!(windows) { "scrcpy.exe" } else { "scrcpy" };
        let Some(exe) = find_on_path(scrcpy_bin) else {
            self.scrcpy_available = false;
            self.status_toast = format!("{scrcpy_bin} not found on PATH");
            return;
        };
        match std::process::Command::new(exe).args(["-s", &serial]).spawn() {
            Ok(_) => self.status_toast = format!("Launched scrcpy for {serial}"),
            Err(e) => self.status_toast = format!("scrcpy launch failed: {e}"),
        }
    }

    fn handle_drag_drop(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let paths: Vec<String> = dropped
            .into_iter()
            .filter_map(|f| f.path.map(|p| p.to_string_lossy().to_string()))
            .collect();
        if !paths.is_empty() {
            self.enqueue_push(paths);
        }
    }

    fn render_modals(&mut self, ctx: &egui::Context, snap: &crate::transfer::QueueSnapshot) {
        if let Some(prompt) = &snap.pending_conflict {
            if let Some(dec) = render_conflict_modal(ctx, prompt) {
                self.engine.resolve_conflict(dec);
            }
        }

        let client = self.client();
        let adbd_root = self.root_state.info.adbd_is_root;
        let use_root = self.root_mode;

        if let Some(dlg) = self.chmod_dlg.as_mut() {
            if let Some(apply) = render_chmod_modal(ctx, dlg) {
                if apply {
                    if let Some(serial) = self.active_serial.clone() {
                        let path = dlg.path.clone();
                        let octal = format!("{:04o}", dlg.octal);
                        let rec = dlg.recursive;
                        let apply_owner = dlg.apply_owner;
                        let run_restorecon = dlg.run_restorecon;
                        let owner = dlg.owner.clone();
                        let tx = self.evt_tx.clone();
                        let client = client.clone();
                        thread::spawn(move || {
                            let root = RootSession::new(client, serial, adbd_root);
                            let mut msg = match chmod_path(&root, &path, &octal, rec) {
                                Ok(()) => format!("chmod {octal} ok"),
                                Err(e) => e.to_string(),
                            };
                            if apply_owner && !owner.trim().is_empty() {
                                match chown_path(&root, &path, owner.trim(), rec) {
                                    Ok(()) => msg.push_str(&format!(" | chown {owner} ok")),
                                    Err(e) => msg.push_str(&format!(" | {e}")),
                                }
                            }
                            if run_restorecon {
                                match restorecon_path(&root, &path, rec) {
                                    Ok(_) => msg.push_str(" | restorecon ok"),
                                    Err(e) => msg.push_str(&format!(" | {e}")),
                                }
                            }
                            let _ = tx.send(AppEvent::OpFinished {
                                msg,
                                refresh_remote: true,
                                refresh_local: false,
                                refresh_mounts: false,
                            });
                        });
                    }
                }
                self.chmod_dlg = None;
            }
        }

        if let Some(dlg) = self.editor_dlg.as_mut() {
            let (close, save) = render_editor_modal(ctx, dlg);
            if save {
                if let Some(serial) = self.active_serial.clone() {
                    dlg.saving = true;
                    let client = client.clone();
                    let path = dlg.remote_path.clone();
                    let content = dlg.content.clone();
                    let tx = self.evt_tx.clone();
                    thread::spawn(move || {
                        let res = if use_root {
                            let r = RootSession::new(client.clone(), serial.clone(), adbd_root);
                            write_remote_text(&client, &serial, Some(&r), &path, &content)
                        } else {
                            write_remote_text(&client, &serial, None, &path, &content)
                        }
                        .map_err(|e| e.to_string());
                        let _ = tx.send(AppEvent::EditorSaved { path, result: res });
                    });
                }
            }
            if close {
                self.editor_dlg = None;
            }
        }

        if let Some(dlg) = self.props_dlg.as_mut() {
            let (close, compute_hash) = render_properties_modal(ctx, dlg);
            if compute_hash {
                dlg.hashing = true;
                let path = dlg.path.clone();
                let is_remote = dlg.is_remote;
                let tx = self.evt_tx.clone();
                if is_remote {
                    if let Some(serial) = self.active_serial.clone() {
                        let client = self.client();
                        let use_root = self.root_mode;
                        let adbd_root = self.root_state.info.adbd_is_root;
                        thread::spawn(move || {
                            let cmd = format!("sha256sum {}", shell_quote(&path));
                            let res = if use_root {
                                let r = RootSession::new(client, serial, adbd_root);
                                r.exec(&cmd, 4096).map(|(o, _)| o)
                            } else {
                                client.shell_exec(&serial, &cmd, 4096)
                            }
                            .map(|o| {
                                o.split_whitespace()
                                    .next()
                                    .unwrap_or("unavailable")
                                    .to_string()
                            })
                            .map_err(|e| e.to_string());
                            let _ = tx.send(AppEvent::HashComputed { path, result: res });
                        });
                    }
                } else {
                    thread::spawn(move || {
                        let res = local_sha256(&PathBuf::from(&path)).map_err(|e| e.to_string());
                        let _ = tx.send(AppEvent::HashComputed { path, result: res });
                    });
                }
            }
            if close {
                self.props_dlg = None;
            }
        }

        if let Some(prompt) = self.input_prompt.as_mut() {
            if let Some(ok) = render_input_prompt(ctx, prompt) {
                let kind = prompt.kind.clone();
                let val = prompt.value.trim().to_string();
                self.input_prompt = None;
                if ok && !val.is_empty() {
                    match kind {
                        InputPromptKind::RemoteMkdir(base) => {
                            let dest = join_remote(&base, &val);
                            self.execute_remote_shell_op(
                                format!("mkdir -p {}", shell_quote(&dest)),
                                format!("mkdir {dest}"),
                                true,
                            );
                        }
                        InputPromptKind::RemoteNewFile(base) => {
                            let dest = join_remote(&base, &val);
                            self.execute_remote_shell_op(
                                format!("touch {}", shell_quote(&dest)),
                                format!("touch {dest}"),
                                true,
                            );
                        }
                        InputPromptKind::RemoteRename(old) => {
                            let parent = crate::adb::parent_remote(&old);
                            let dest = join_remote(&parent, &val);
                            self.execute_remote_shell_op(
                                format!("mv {} {}", shell_quote(&old), shell_quote(&dest)),
                                "rename".into(),
                                true,
                            );
                        }
                        InputPromptKind::LocalMkdir(base) => {
                            let dest = PathBuf::from(base).join(&val);
                            match fs::create_dir_all(&dest) {
                                Ok(()) => {
                                    self.status_toast = format!("Created {}", dest.display());
                                    self.refresh_local();
                                }
                                Err(e) => self.status_toast = format!("mkdir failed: {e}"),
                            }
                        }
                        InputPromptKind::LocalRename(old) => {
                            let old_p = PathBuf::from(&old);
                            if let Some(parent) = old_p.parent() {
                                let dest = parent.join(&val);
                                match fs::rename(&old_p, &dest) {
                                    Ok(()) => {
                                        self.status_toast = "Renamed".into();
                                        self.refresh_local();
                                    }
                                    Err(e) => self.status_toast = format!("Rename failed: {e}"),
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(dlg) = self.delete_confirm.take() {
            if let Some(confirm) = render_delete_confirm(ctx, &dlg) {
                if confirm {
                    if dlg.is_remote {
                        let args = dlg
                            .targets
                            .iter()
                            .map(|p| shell_quote(p))
                            .collect::<Vec<_>>()
                            .join(" ");
                        self.execute_remote_shell_op(
                            format!("rm -rf -- {args}"),
                            format!("delete {} item(s)", dlg.targets.len()),
                            true,
                        );
                    } else {
                        let mut ok_count = 0usize;
                        for t in &dlg.targets {
                            let p = PathBuf::from(t);
                            let res = if p.is_dir() {
                                fs::remove_dir_all(&p)
                            } else {
                                fs::remove_file(&p)
                            };
                            if res.is_ok() {
                                ok_count += 1;
                            }
                        }
                        self.status_toast = format!("Deleted {ok_count}/{} local item(s)", dlg.targets.len());
                        self.refresh_local();
                    }
                }
            } else {
                self.delete_confirm = Some(dlg);
            }
        }

        if let Some((src, is_move)) = self.pending_copy_move.clone() {
            let mut close = false;
            let mut run = false;
            let verb = if is_move { "Move" } else { "Copy" };
            egui::Window::new(format!("{verb} on Android"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(format!("Source: {src}"));
                    ui.label("Destination path:");
                    ui.add(egui::TextEdit::singleline(&mut self.pending_copy_move_dest).desired_width(360.0));
                    ui.horizontal(|ui| {
                        if ui.button(verb).clicked() {
                            run = true;
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            if run {
                let dst = self.pending_copy_move_dest.trim().to_string();
                if !dst.is_empty() {
                    let cmd = if is_move {
                        format!("mv {} {}", shell_quote(&src), shell_quote(&dst))
                    } else {
                        format!("cp -a {} {}", shell_quote(&src), shell_quote(&dst))
                    };
                    self.execute_remote_shell_op(cmd, verb.to_string(), true);
                }
            }
            if close {
                self.pending_copy_move = None;
            }
        }

        if let Some(wact) = render_wireless_dialog(ctx, &mut self.wireless_dlg) {
            let tx = self.evt_tx.clone();
            let client = self.client();
            let adb_cfg = self.config.adb_path.clone();
            match wact {
                WirelessAction::Connect(target) => {
                    self.wireless_dlg.status = format!("Connecting to {target}...");
                    thread::spawn(move || {
                        let msg = match client.host_connect(&target) {
                            Ok(o) => o,
                            Err(e) => format!("Connect error: {e}"),
                        };
                        let _ = tx.send(AppEvent::WirelessResult { msg });
                    });
                }
                WirelessAction::Disconnect(target) => {
                    self.wireless_dlg.status = format!("Disconnecting {target}...");
                    thread::spawn(move || {
                        let msg = match client.host_disconnect(&target) {
                            Ok(o) => o,
                            Err(e) => format!("Disconnect error: {e}"),
                        };
                        let _ = tx.send(AppEvent::WirelessResult { msg });
                    });
                }
                WirelessAction::Pair(target, code) => {
                    self.wireless_dlg.status = format!("Pairing with {target}...");
                    thread::spawn(move || {
                        let msg = match find_adb_executable(&adb_cfg) {
                            Some(adb) => match run_adb_cli(&adb, &["pair", &target, &code]) {
                                Ok(o) => o,
                                Err(e) => format!("Pair failed: {e}"),
                            },
                            None => "adb.exe not found".into(),
                        };
                        let _ = tx.send(AppEvent::WirelessResult { msg });
                    });
                }
            }
        }

        if let Some(mut dlg) = self.batch_dlg.take() {
            let is_remote = dlg.is_remote;
            let items_snapshot = dlg.items.clone();
            let apply = render_batch_rename_dialog(ctx, &mut dlg);
            match apply {
                Some(true) => {
                    let names: Vec<String> = items_snapshot.iter().map(|(_, n)| n.clone()).collect();
                    let preview = crate::ops::compute_batch_rename(&names, &dlg.opts);
                    if is_remote {
                        let mut script = String::new();
                        for ((full, _), p) in items_snapshot.iter().zip(preview.iter()) {
                            if p.old_name != p.new_name {
                                let stem_dir = crate::adb::parent_remote(full);
                                let dest = join_remote(&stem_dir, &p.new_name);
                                script.push_str(&format!(
                                    "mv {} {} && ",
                                    shell_quote(full),
                                    shell_quote(&dest)
                                ));
                            }
                        }
                        if !script.is_empty() {
                            script.push_str("true");
                            self.execute_remote_shell_op(script, "batch rename".into(), true);
                        }
                    } else {
                        let mut ok = 0usize;
                        for ((full, _), p) in items_snapshot.iter().zip(preview.iter()) {
                            if p.old_name != p.new_name {
                                let src = PathBuf::from(full);
                                if let Some(parent) = src.parent() {
                                    let dest = parent.join(&p.new_name);
                                    if std::fs::rename(&src, &dest).is_ok() {
                                        ok += 1;
                                    }
                                }
                            }
                        }
                        self.status_toast = format!("Renamed {ok} local item(s)");
                        self.refresh_local();
                    }
                    self.batch_dlg = None;
                }
                Some(false) => {}
                None => {
                    if dlg.open {
                        self.batch_dlg = Some(dlg);
                    }
                }
            }
        }

        if let Some(mut dlg) = self.sync_dlg.take() {
            let act = render_sync_diff_dialog(ctx, &mut dlg);
            match act {
                Some(SyncDialogAction::EnqueuePush(paths)) => self.enqueue_push(paths),
                Some(SyncDialogAction::EnqueuePull(paths)) => self.enqueue_pull(paths),
                None => {
                    if dlg.open {
                        self.sync_dlg = Some(dlg);
                    }
                }
            }
        }

        if let Some(mut dlg) = self.search_dlg.take() {
            let act = render_search_dialog(ctx, &mut dlg);
            match act {
                Some(SearchDialogAction::Run(base, query)) => {
                    if let Some(serial) = self.active_serial.clone() {
                        let client = self.client();
                        let use_root = self.root_mode;
                        let adbd_root = self.root_state.info.adbd_is_root;
                        let tx = self.evt_tx.clone();
                        let q_owned = query.clone();
                        thread::spawn(move || {
                            let pattern = format!("*{}*", q_owned);
                            let cmd = format!(
                                "find {} -maxdepth 6 -iname {} 2>/dev/null",
                                shell_quote(&base),
                                shell_quote(&pattern)
                            );
                            let result = if use_root {
                                let root = RootSession::new(client, serial, adbd_root);
                                root.exec(&cmd, 4 * 1024 * 1024)
                                    .map(|(o, _)| o)
                                    .map_err(|e| e.to_string())
                            } else {
                                client.shell_exec(&serial, &cmd, 4 * 1024 * 1024).map_err(|e| e.to_string())
                            }
                            .map(|out| {
                                let mut lines: Vec<String> = out
                                    .lines()
                                    .map(|l| l.trim().to_string())
                                    .filter(|l| !l.is_empty() && !l.contains("Permission denied"))
                                    .collect();
                                lines.truncate(2000);
                                lines
                            });
                            let _ = tx.send(AppEvent::SearchDone { query, result });
                        });
                    }
                    self.search_dlg = Some(dlg);
                }
                Some(SearchDialogAction::OpenParent(parent)) => {
                    dlg.open = false;
                    self.remote_pane.path = parent.clone();
                    self.remote_pane.path_input = parent.clone();
                    self.remote_pane.note_navigated(&parent);
                    self.refresh_remote();
                }
                None => {
                    if dlg.open {
                        self.search_dlg = Some(dlg);
                    }
                }
            }
        }

        if render_settings_dialog(ctx, &mut self.settings_dlg) {
            self.config = self.settings_dlg.draft.clone();
            self.config.save();
            theme::apply_theme_and_style(ctx, &self.config.theme, self.config.ui_scale);
            self.engine
                .update_connection(self.config.socket_addr(), self.config.socket_timeout_secs);
            self.terminal
                .set_limits(self.config.terminal_max_lines, self.dark_mode());
            self.logcat.set_max_lines(self.config.logcat_max_lines);
            self.status_toast = "Settings saved".into();
        }
    }
}

impl eframe::App for AdbDeckApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::Palette::for_theme(self.config.theme)
            .bg_canvas
            .to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.config.save();
        self.terminal.disconnect();
        self.logcat.stop();
        self._tracker.stop();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.shutting_down {
            return;
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing {
            self.shutting_down = true;
            // Hide immediately so close feels instantaneous while OpenGL/WGL drains silently.
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.config.save();
            return;
        }

        let dirty = self.poll_events();
        if self.pending_close_app {
            self.pending_close_app = false;
            self.config.save();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        self.handle_drag_drop(ctx);

        let snap = self.engine.snapshot();
        if dirty || self.engine.has_activity() || self.terminal.is_connected() {
            // Keep smooth ~30 Hz updates during active streaming/terminal; sleep when idle (~0% CPU).
            ctx.request_repaint_after(Duration::from_millis(33));
        }

        let dark = self.dark_mode();
        let pal = theme::Palette::for_theme(self.config.theme);

        // Top toolbar — compact, grouped, zero-overlap at any window width
        egui::TopBottomPanel::top("top_toolbar")
            .exact_height(46.0)
            .frame(
                egui::Frame::NONE
                    .fill(pal.bg_panel)
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .stroke(egui::Stroke::new(1.0_f32, pal.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let brand_color = if self.root_mode { pal.warning } else { pal.accent };
                    ui.add(
                        egui::Label::new(
                            RichText::new("AdbDeck")
                                .font(egui::FontId::new(16.0, theme::semibold_family()))
                                .color(brand_color),
                        )
                        .selectable(false),
                    );
                    ui.separator();

                    // Device selector (compact, truncates cleanly)
                    let sel_label = self
                        .active_serial
                        .as_ref()
                        .and_then(|s| self.devices.iter().find(|d| &d.serial == s))
                        .map(|d| format!("{} [{}]", d.display_name(), d.state.label()))
                        .unwrap_or_else(|| "No device".into());

                    let mut next_serial = None;
                    egui::ComboBox::from_id_salt("device_picker")
                        .width(210.0)
                        .truncate()
                        .selected_text(sel_label)
                        .show_ui(ui, |ui| {
                            for d in &self.devices {
                                let txt = format!(
                                    "{} {} [{}]",
                                    if d.is_wireless() { "[Wi-Fi]" } else { "[USB]" },
                                    d.display_name(),
                                    d.state.label()
                                );
                                if ui
                                    .selectable_label(
                                        self.active_serial.as_deref() == Some(d.serial.as_str()),
                                        txt,
                                    )
                                    .clicked()
                                {
                                    next_serial = Some(d.serial.clone());
                                }
                            }
                        });
                    if let Some(s) = next_serial {
                        self.select_device(s);
                    }

                    // Compact Root Mode pill
                    let is_rooted = self.root_state.info.kind.is_rooted();
                    let root_lbl = if self.root_mode {
                        "ROOT ON"
                    } else if is_rooted {
                        "ROOT"
                    } else {
                        "No Root"
                    };
                    let root_btn = if self.root_mode {
                        egui::Button::new(RichText::new(root_lbl).color(pal.warning).small())
                            .fill(pal.warning_soft)
                            .stroke(egui::Stroke::new(1.0_f32, pal.warning))
                    } else if is_rooted {
                        egui::Button::new(RichText::new(root_lbl).color(pal.text_primary).small())
                    } else {
                        egui::Button::new(RichText::new(root_lbl).color(pal.text_muted).small())
                    };
                    if ui
                        .add_enabled(is_rooted || self.root_mode, root_btn)
                        .on_hover_text(format!(
                            "Root: {} — click to toggle persistent su elevation",
                            self.root_state.info.kind.label()
                        ))
                        .clicked()
                    {
                        self.root_mode = !self.root_mode;
                        self.refresh_remote();
                        if self.config.dual_remote {
                            self.refresh_remote_b();
                        }
                    }

                    ui.separator();

                    // Grouped Menus with crisp vector SVG-style icons + chevrons
                    theme::icon_menu_button(
                        ui,
                        "toolbar_view_menu",
                        theme::MenuIcon::ViewEye,
                        "View",
                        pal,
                        |ui| {
                            ui.set_min_width(210.0);
                            if ui.checkbox(&mut self.config.dual_pane, "Dual Pane").changed() {
                                self.config.save();
                            }
                            ui.add_enabled_ui(self.config.dual_pane, |ui| {
                                if ui.checkbox(&mut self.config.dual_remote, "Dual Remote (Android <-> Android)").changed() {
                                    if self.config.dual_remote {
                                        self.refresh_remote_b();
                                    }
                                    self.config.save();
                                }
                            });
                            let _ = ui.checkbox(&mut self.preview.open, "Quick Preview Panel");
                            ui.checkbox(&mut self.config.show_hidden, "Show Hidden Files");
                            ui.separator();
                            ui.label(RichText::new("Theme").small().weak());
                            for tmode in ThemeMode::ALL {
                                if ui
                                    .selectable_label(self.config.theme == tmode, tmode.label())
                                    .clicked()
                                {
                                    self.config.theme = tmode;
                                    theme::apply_theme_and_style(ctx, &self.config.theme, self.config.ui_scale);
                                    self.config.save();
                                }
                            }
                            ui.separator();
                            ui.label(RichText::new("CRT Filter").small().weak());
                            for mode in [
                                crate::config::CrtMode::Off,
                                crate::config::CrtMode::Static,
                                crate::config::CrtMode::Animated,
                            ] {
                                if ui
                                    .selectable_label(self.config.crt_mode == mode, mode.label())
                                    .clicked()
                                {
                                    self.config.crt_mode = mode;
                                    self.config.save();
                                }
                            }
                        },
                    );

                    theme::icon_menu_button(
                        ui,
                        "toolbar_tools_menu",
                        theme::MenuIcon::ToolsWrench,
                        "Tools",
                        pal,
                        |ui| {
                            ui.set_min_width(190.0);
                            if ui.button("Wireless ADB...").clicked() {
                                self.wireless_dlg.open = true;
                                ui.close_menu();
                            }
                            if ui.button("Install APK...").clicked() {
                                if let Some(p) = rfd::FileDialog::new()
                                    .add_filter("Android Package", &["apk"])
                                    .pick_file()
                                {
                                    self.install_apk(p);
                                }
                                ui.close_menu();
                            }
                            if ui
                                .add_enabled(self.active_device_online(), egui::Button::new("Capture Screenshot"))
                                .clicked()
                            {
                                self.take_screenshot();
                                ui.close_menu();
                            }
                            if self.scrcpy_available
                                && ui
                                    .add_enabled(self.active_device_online(), egui::Button::new("Launch scrcpy"))
                                    .clicked()
                            {
                                self.launch_scrcpy();
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("Start ADB Server").clicked() {
                                let cfg = self.config.adb_path.clone();
                                let tx = self.evt_tx.clone();
                                thread::spawn(move || {
                                    let msg = match start_adb_server(&cfg) {
                                        Ok(p) => format!("ADB server started ({})", p.display()),
                                        Err(e) => e,
                                    };
                                    let _ = tx.send(AppEvent::OpFinished {
                                        msg,
                                        refresh_remote: false,
                                        refresh_local: false,
                                        refresh_mounts: false,
                                    });
                                });
                                ui.close_menu();
                            }
                        },
                    );

                    // Compact square 28x28 vector icon actions on the right
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if theme::icon_button(ui, theme::ToolbarIcon::Settings, "Settings", false, pal, None).clicked() {
                            self.settings_dlg.draft = self.config.clone();
                            self.settings_dlg.open = true;
                        }
                        let (t_icon, t_tip) = if dark {
                            (
                                theme::ToolbarIcon::ThemeSun,
                                format!("Theme: {} (click to cycle)", self.config.theme.label()),
                            )
                        } else {
                            (
                                theme::ToolbarIcon::ThemeMoon,
                                format!("Theme: {} (click to cycle)", self.config.theme.label()),
                            )
                        };
                        if theme::icon_button(ui, t_icon, &t_tip, false, pal, None).clicked() {
                            self.config.theme = self.config.theme.next();
                            theme::apply_theme_and_style(ctx, &self.config.theme, self.config.ui_scale);
                            self.config.save();
                        }
                        let crt_tip = format!(
                            "CRT Filter: {} (click to cycle Off / Static / Animated)",
                            self.config.crt_mode.label()
                        );
                        let crt_active = self.config.crt_mode != crate::config::CrtMode::Off;
                        let crt_accent = if self.config.crt_mode == crate::config::CrtMode::Animated {
                            Some(pal.success)
                        } else {
                            None
                        };
                        if theme::icon_button(ui, theme::ToolbarIcon::Crt, &crt_tip, crt_active, pal, crt_accent).clicked() {
                            self.config.crt_mode = self.config.crt_mode.next();
                            self.config.save();
                        }
                        if ui
                            .add_enabled_ui(self.active_device_online(), |ui| {
                                theme::icon_button(ui, theme::ToolbarIcon::Screenshot, "Capture Screenshot", false, pal, None)
                            })
                            .inner
                            .clicked()
                        {
                            self.take_screenshot();
                        }
                        if theme::icon_button(ui, theme::ToolbarIcon::Preview, "Toggle Quick Preview", self.preview.open, pal, None).clicked() {
                            self.preview.open = !self.preview.open;
                        }
                        if self.config.dual_pane
                            && theme::icon_button(
                                ui,
                                theme::ToolbarIcon::DualRemote,
                                "Toggle Dual Remote (Android <-> Android)",
                                self.config.dual_remote,
                                pal,
                                None,
                            )
                            .clicked()
                        {
                            self.config.dual_remote = !self.config.dual_remote;
                            if self.config.dual_remote {
                                self.refresh_remote_b();
                            }
                            self.config.save();
                        }
                        if theme::icon_button(ui, theme::ToolbarIcon::Split, "Toggle Dual Pane", self.config.dual_pane, pal, None).clicked() {
                            self.config.dual_pane = !self.config.dual_pane;
                            self.config.save();
                        }
                    });
                });
            });

        // Status bar
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(28.0)
            .frame(
                egui::Frame::NONE
                    .fill(pal.bg_panel)
                    .inner_margin(egui::Margin::symmetric(14, 4))
                    .stroke(egui::Stroke::new(1.0_f32, pal.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let dot_color = if self.server_connected {
                        pal.success
                    } else {
                        pal.danger
                    };
                    ui.add(egui::Label::new(RichText::new("●").color(dot_color)).selectable(false));
                    ui.add(egui::Label::new(RichText::new(&self.server_msg).color(pal.text_muted)).selectable(false));
                    ui.separator();
                    ui.add(egui::Label::new(RichText::new(&self.status_toast).color(pal.text_secondary)).selectable(false));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.bottom_open && ui.button("Show Panel ^").clicked() {
                            self.bottom_open = true;
                        }
                        if snap.active_files > 0 {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "Transferring: {}/{}  •  {}/s",
                                        snap.done_files,
                                        snap.total_files,
                                        crate::adb::format_bytes(snap.aggregate_speed_bps as u64)
                                    ))
                                    .color(pal.accent),
                                )
                                .selectable(false),
                            );
                        }
                    });
                });
            });

        // Bottom dock (Transfers / Terminal / Logcat / Root Tools)
        if self.bottom_open {
            egui::TopBottomPanel::bottom("bottom_dock")
                .resizable(true)
                .default_height(self.bottom_height.max(260.0))
                .min_height(170.0)
                .max_height(560.0)
                .frame(
                    egui::Frame::NONE
                        .fill(pal.bg_panel)
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .stroke(egui::Stroke::new(1.0_f32, pal.border)),
                )
                .show(ctx, |ui| {
                    self.bottom_height = ui.available_height();
                    ui.horizontal(|ui| {
                        let q_badge = if snap.active_files > 0 {
                            format!("Transfers ({} active)", snap.active_files)
                        } else if snap.total_files > 0 {
                            format!("Transfers ({})", snap.total_files)
                        } else {
                            "Transfers".into()
                        };
                        ui.selectable_value(&mut self.bottom_tab, BottomTab::Transfers, q_badge);
                        ui.selectable_value(&mut self.bottom_tab, BottomTab::Terminal, "Terminal");
                        ui.selectable_value(&mut self.bottom_tab, BottomTab::Logcat, "Logcat");
                        if ui
                            .selectable_label(self.bottom_tab == BottomTab::RootTools, "Root Tools")
                            .clicked()
                        {
                            self.bottom_tab = BottomTab::RootTools;
                            if self.root_state.mounts.is_empty() && self.active_device_online() {
                                self.refresh_mounts();
                            }
                        }
                        if ui
                            .selectable_label(self.bottom_tab == BottomTab::Apps, "Apps")
                            .clicked()
                        {
                            self.bottom_tab = BottomTab::Apps;
                            if self.apps.packages.is_empty() && !self.apps.loading && self.active_device_online() {
                                self.apps.loading = true;
                                self.load_apps();
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Hide v").clicked() {
                                self.bottom_open = false;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);

                    match self.bottom_tab {
                        BottomTab::Transfers => {
                            transfers_ui(
                                ui,
                                &self.engine,
                                &snap,
                                self.config.default_conflict_policy.clone(),
                                self.config.io_buffer_kib,
                                self.use_v2_sync(),
                                dark,
                                &mut self.config,
                                &mut self.post_action,
                            );
                        }
                        BottomTab::Terminal => {
                            let client = self.client();
                            let ser = self.active_serial.as_deref();
                            let prefer_v2 = self.prefer_shell_v2();
                            let rooted = self.root_state.info.kind.is_rooted();
                            let snippets = self.config.snippets.clone();
                            self.terminal.ui(
                                ui,
                                &client,
                                ser,
                                prefer_v2,
                                rooted,
                                &snippets,
                                pal,
                            );
                        }
                        BottomTab::Logcat => {
                            let client = self.client();
                            let ser = self.active_serial.as_deref();
                            let prefer_v2 = self.prefer_shell_v2();
                            self.logcat.ui(ui, &client, ser, prefer_v2, dark);
                        }
                        BottomTab::RootTools => {
                            let has_dev = self.active_device_online();
                            if let Some(ract) = root_panel_ui(ui, &mut self.root_state, has_dev) {
                                self.handle_root_panel_action(ract);
                            }
                        }
                        BottomTab::Apps => {
                            let has_dev = self.active_device_online();
                            if let Some(aact) = apps_panel_ui(ui, &mut self.apps, has_dev, self.root_mode) {
                                self.handle_apps_action(aact);
                            }
                        }
                    }
                });
        }

        // Quick preview right side panel
        if self.preview.open {
            let mut preview = std::mem::take(&mut self.preview);
            preview.ui(ctx);
            self.preview = preview;
        }

        // Central dual-pane file browser inside calm tonal Layer-1 cards
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(pal.bg_canvas)
                    .inner_margin(egui::Margin::symmetric(12, 10)),
            )
            .show(ctx, |ui| {
                let has_dev = self.active_device_online();
                let card_frame = egui::Frame::NONE
                    .fill(pal.bg_card)
                    .corner_radius(egui::CornerRadius::same(10))
                    .stroke(egui::Stroke::new(1.0_f32, pal.border))
                    .inner_margin(egui::Margin::same(12));

                if self.config.dual_pane {
                    let full_rect = ui.available_rect_before_wrap();
                    let gap = 10.0_f32;
                    let ratio = self.config.dual_split_ratio.clamp(0.25, 0.75);
                    let usable_w = (full_rect.width() - gap).max(200.0);
                    let left_w = (usable_w * ratio).round();
                    let right_w = (usable_w - left_w).max(100.0);

                    let left_rect = egui::Rect::from_min_size(
                        full_rect.min,
                        egui::Vec2::new(left_w, full_rect.height()),
                    );
                    let split_rect = egui::Rect::from_min_size(
                        egui::Pos2::new(left_rect.max.x, full_rect.min.y),
                        egui::Vec2::new(gap, full_rect.height()),
                    );
                    let right_rect = egui::Rect::from_min_size(
                        egui::Pos2::new(split_rect.max.x, full_rect.min.y),
                        egui::Vec2::new(right_w, full_rect.height()),
                    );

                    // Left pane — unique id_salt prevents egui_extras resize_column ID collisions!
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .id_salt("adbdeck_pane_left")
                            .max_rect(left_rect),
                        |ui| {
                        ui.set_clip_rect(left_rect);
                        card_frame.show(ui, |ui| {
                            let inner_rect = ui.max_rect();
                            ui.set_min_size(inner_rect.size());
                            ui.set_max_size(inner_rect.size());
                            ui.set_clip_rect(inner_rect.expand(1.0));
                            ui.vertical(|ui| {
                                if self.config.dual_remote {
                                    if let Some(act) = self.remote_pane_b.ui(
                                        ui,
                                        &self.config.bookmarks,
                                        &self.config.root_bookmarks,
                                        self.config.show_hidden,
                                        has_dev,
                                        self.root_mode,
                                        pal,
                                        self.remote_disk_b,
                                    ) {
                                        self.handle_remote_b_action(act);
                                    }
                                } else if let Some(act) = self.local_pane.ui(
                                    ui,
                                    self.config.show_hidden,
                                    has_dev,
                                    pal,
                                    self.local_disk,
                                ) {
                                    self.handle_local_action(act);
                                }
                            });
                        });
                    });

                    // Draggable vertical splitter between left & right panes
                    let split_resp = ui
                        .interact(split_rect, ui.id().with("dual_pane_splitter"), egui::Sense::drag())
                        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                    if split_resp.dragged() {
                        let new_left = (left_w + split_resp.drag_delta().x).clamp(usable_w * 0.25, usable_w * 0.75);
                        self.config.dual_split_ratio = new_left / usable_w;
                    }
                    if split_resp.drag_stopped() {
                        self.config.save();
                    }
                    let line_col = if split_resp.hovered() || split_resp.dragged() {
                        pal.accent
                    } else {
                        pal.border
                    };
                    let mid_x = split_rect.center().x;
                    ui.painter().line_segment(
                        [
                            egui::Pos2::new(mid_x, split_rect.top() + 18.0),
                            egui::Pos2::new(mid_x, split_rect.bottom() - 18.0),
                        ],
                        egui::Stroke::new(if split_resp.hovered() || split_resp.dragged() { 2.5_f32 } else { 1.0_f32 }, line_col),
                    );

                    // Right pane — unique id_salt prevents egui_extras resize_column ID collisions!
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .id_salt("adbdeck_pane_right")
                            .max_rect(right_rect),
                        |ui| {
                        ui.set_clip_rect(right_rect);
                        card_frame.show(ui, |ui| {
                            let inner_rect = ui.max_rect();
                            ui.set_min_size(inner_rect.size());
                            ui.set_max_size(inner_rect.size());
                            ui.set_clip_rect(inner_rect.expand(1.0));
                            ui.vertical(|ui| {
                                if let Some(act) = self.remote_pane.ui(
                                    ui,
                                    &self.config.bookmarks,
                                    &self.config.root_bookmarks,
                                    self.config.show_hidden,
                                    has_dev,
                                    self.root_mode,
                                    pal,
                                    self.remote_disk,
                                ) {
                                    self.handle_remote_action(act);
                                }
                            });
                        });
                    });
                } else {
                    card_frame.show(ui, |ui| {
                        let inner_rect = ui.max_rect();
                        ui.set_clip_rect(inner_rect.expand(1.0));
                        if let Some(act) = self.remote_pane.ui(
                            ui,
                            &self.config.bookmarks,
                            &self.config.root_bookmarks,
                            self.config.show_hidden,
                            has_dev,
                            self.root_mode,
                            pal,
                            self.remote_disk,
                        ) {
                            self.handle_remote_action(act);
                        }
                    });
                }
            });

        // Visual drag-over hint when dragging files from Explorer
        if !ctx.input(|i| i.raw.hovered_files.is_empty()) {
            let rect = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop_overlay"),
            ));
            painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(14, 116, 144, 90));
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("Drop to stream push into {}", self.remote_pane.path),
                egui::FontId::proportional(22.0),
                Color32::WHITE,
            );
        }

        self.render_modals(ctx, &snap);
        let t = ctx.input(|i| i.time);
        theme::draw_crt_overlay(ctx, self.config.crt_mode, self.config.theme, t);
    }
}

fn spawn_local_list(path: PathBuf, tx: Sender<AppEvent>) {
    thread::spawn(move || {
        let res = (|| -> Result<Vec<LocalEntry>, String> {
            let rd = fs::read_dir(&path).map_err(|e| e.to_string())?;
            let mut entries = Vec::new();
            for entry in rd.flatten() {
                let p = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                let meta = entry.metadata().ok();
                let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let mtime = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                entries.push(LocalEntry {
                    name,
                    path: p,
                    is_dir,
                    size,
                    mtime,
                });
            }
            Ok(entries)
        })();
        let _ = tx.send(AppEvent::LocalListed { path, result: res });
    });
}

fn is_protected_path(path: &str) -> bool {
    let p = path.trim();
    p == "/"
        || p.starts_with("/system")
        || p.starts_with("/vendor")
        || p.starts_with("/product")
        || p.starts_with("/data/app")
        || p.starts_with("/data/system")
        || p.starts_with("/boot")
}


fn find_on_path(exe: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let cand = dir.join(exe);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}
