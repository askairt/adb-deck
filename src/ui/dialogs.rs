use crate::adb::{format_bytes, format_mode};
use crate::config::{AppConfig, ConflictPolicy, CrtMode, ThemeMode};
use crate::transfer::{ConflictDecision, ConflictPrompt};
use egui::{Color32, RichText, ScrollArea, TextEdit};

pub struct ChmodDialog {
    pub path: String,
    pub octal: u32,
    pub owner: String,
    pub recursive: bool,
    pub apply_owner: bool,
    pub run_restorecon: bool,
}

impl ChmodDialog {
    pub fn new(path: String, current_mode: u32, owner: String) -> Self {
        Self {
            path,
            octal: current_mode & 0o7777,
            owner,
            recursive: false,
            apply_owner: false,
            run_restorecon: false,
        }
    }
}

pub struct TextEditorDialog {
    pub remote_path: String,
    pub content: String,
    pub original: String,
    pub saving: bool,
    pub error: Option<String>,
}

pub struct PropertiesDialog {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub mode: u32,
    pub owner: String,
    pub symlink_target: Option<String>,
    pub sha256: Option<String>,
    pub hashing: bool,
    pub is_remote: bool,
}

pub struct InputPrompt {
    pub title: String,
    pub label: String,
    pub value: String,
    pub kind: InputPromptKind,
}

#[derive(Debug, Clone)]
pub enum InputPromptKind {
    RemoteMkdir(String),
    RemoteNewFile(String),
    RemoteRename(String),
    LocalMkdir(String),
    LocalRename(String),
}

pub struct DeleteConfirm {
    pub is_remote: bool,
    pub targets: Vec<String>,
    pub protected_warning: bool,
}

#[derive(Default)]
pub struct WirelessDialog {
    pub open: bool,
    pub host_port: String,
    pub pair_host_port: String,
    pub pair_code: String,
    pub status: String,
}

pub struct SettingsDialog {
    pub open: bool,
    pub draft: AppConfig,
}

pub fn render_conflict_modal(ctx: &egui::Context, prompt: &ConflictPrompt) -> Option<ConflictDecision> {
    let mut decision = None;
    egui::Window::new("File Already Exists")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(380.0);
            ui.label(RichText::new(&prompt.file_name).strong());
            ui.label(RichText::new(&prompt.dst_path).small().weak());
            ui.add_space(6.0);
            egui::Grid::new("conflict_grid").num_columns(2).show(ui, |ui| {
                ui.label("Source size:");
                ui.monospace(format_bytes(prompt.src_size));
                ui.end_row();
                ui.label("Existing size:");
                ui.monospace(format_bytes(prompt.dst_size));
                ui.end_row();
            });
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Overwrite").clicked() {
                    decision = Some(ConflictDecision::Overwrite);
                }
                if ui.button("Overwrite All").clicked() {
                    decision = Some(ConflictDecision::OverwriteAll);
                }
                if ui.button("Skip").clicked() {
                    decision = Some(ConflictDecision::Skip);
                }
                if ui.button("Skip All").clicked() {
                    decision = Some(ConflictDecision::SkipAll);
                }
                if ui.button("Auto-Rename").clicked() {
                    decision = Some(ConflictDecision::AutoRename);
                }
                if prompt.dst_size > 0 && prompt.dst_size < prompt.src_size {
                    if ui
                        .button(RichText::new("Resume").color(Color32::from_rgb(74, 222, 128)))
                        .on_hover_text("Continue from the existing partial file")
                        .clicked()
                    {
                        decision = Some(ConflictDecision::Resume);
                    }
                }
                if ui.button(RichText::new("Cancel All").color(Color32::from_rgb(248, 113, 113))).clicked() {
                    decision = Some(ConflictDecision::CancelAll);
                }
            });
        });
    decision
}

/// Returns `Some(true)` to apply, `Some(false)` to cancel.
pub fn render_chmod_modal(ctx: &egui::Context, dlg: &mut ChmodDialog) -> Option<bool> {
    let mut result = None;
    egui::Window::new("Permissions & Ownership")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(340.0);
            ui.label(RichText::new(&dlg.path).small().monospace());
            ui.add_space(6.0);

            egui::Grid::new("chmod_matrix")
                .striped(true)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    ui.label("");
                    ui.strong("Read");
                    ui.strong("Write");
                    ui.strong("Exec");
                    ui.end_row();
                    for (label, shift) in [("Owner", 6), ("Group", 3), ("Other", 0)] {
                        ui.strong(label);
                        for bit in [4u32, 2u32, 1u32] {
                            let mask = bit << shift;
                            let mut on = (dlg.octal & mask) != 0;
                            if ui.checkbox(&mut on, "").changed() {
                                if on {
                                    dlg.octal |= mask;
                                } else {
                                    dlg.octal &= !mask;
                                }
                            }
                        }
                        ui.end_row();
                    }
                });

            ui.horizontal(|ui| {
                for (lbl, bit) in [("SetUID", 0o4000), ("SetGID", 0o2000), ("Sticky", 0o1000)] {
                    let mut on = (dlg.octal & bit) != 0;
                    if ui.checkbox(&mut on, lbl).changed() {
                        if on {
                            dlg.octal |= bit;
                        } else {
                            dlg.octal &= !bit;
                        }
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Octal:");
                ui.monospace(format!("{:04o}", dlg.octal));
                ui.separator();
                ui.monospace(format_mode(dlg.octal | 0o100000));
                if ui.small_button("0644").clicked() {
                    dlg.octal = 0o0644;
                }
                if ui.small_button("0755").clicked() {
                    dlg.octal = 0o0755;
                }
                if ui.small_button("0777").clicked() {
                    dlg.octal = 0o0777;
                }
            });

            ui.separator();
            ui.checkbox(&mut dlg.apply_owner, "Also change owner:group (chown)");
            if dlg.apply_owner {
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut dlg.owner).desired_width(160.0));
                    for preset in ["root:root", "system:system", "shell:shell"] {
                        if ui.small_button(preset).clicked() {
                            dlg.owner = preset.to_string();
                        }
                    }
                });
            }
            ui.checkbox(&mut dlg.recursive, "Apply recursively (-R)");
            ui.checkbox(&mut dlg.run_restorecon, "Restore SELinux context (restorecon)");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Apply").clicked() {
                    result = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    result = Some(false);
                }
            });
        });
    result
}

/// Returns `(close, save_requested)`.
pub fn render_editor_modal(ctx: &egui::Context, dlg: &mut TextEditorDialog) -> (bool, bool) {
    let mut close = false;
    let mut save = false;
    egui::Window::new(format!("Edit: {}", dlg.remote_path))
        .default_size([720.0, 500.0])
        .resizable(true)
        .show(ctx, |ui| {
            let dirty = dlg.content != dlg.original;
            ui.horizontal(|ui| {
                ui.label(RichText::new(&dlg.remote_path).small().monospace());
                if dirty {
                    ui.label(RichText::new("(modified)").small().color(Color32::from_rgb(251, 191, 36)));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                    if ui.add_enabled(!dlg.saving && dirty, egui::Button::new("Save")).clicked() {
                        save = true;
                    }
                });
            });
            if let Some(err) = &dlg.error {
                ui.label(RichText::new(err).small().color(Color32::from_rgb(248, 113, 113)));
            }
            ScrollArea::both().show(ui, |ui| {
                ui.add_sized(
                    ui.available_size(),
                    TextEdit::multiline(&mut dlg.content)
                        .font(egui::TextStyle::Monospace)
                        .code_editor(),
                );
            });
        });
    (close, save)
}

/// Returns `(close, compute_hash)`.
pub fn render_properties_modal(ctx: &egui::Context, dlg: &PropertiesDialog) -> (bool, bool) {
    let mut close = false;
    let mut hash = false;
    egui::Window::new(format!("Properties: {}", dlg.name))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(400.0);
            egui::Grid::new("props_grid").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                ui.strong("Path:");
                ui.label(RichText::new(&dlg.path).monospace().small());
                ui.end_row();
                ui.strong("Size:");
                ui.label(format!("{} ({} bytes)", format_bytes(dlg.size), dlg.size));
                ui.end_row();
                if dlg.is_remote {
                    ui.strong("Permissions:");
                    ui.monospace(format!("{} ({:04o})", format_mode(dlg.mode), dlg.mode & 0o7777));
                    ui.end_row();
                    ui.strong("Owner:");
                    ui.monospace(&dlg.owner);
                    ui.end_row();
                }
                if let Some(t) = &dlg.symlink_target {
                    ui.strong("Target:");
                    ui.monospace(t);
                    ui.end_row();
                }
                ui.strong("SHA-256:");
                if let Some(h) = &dlg.sha256 {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(h).monospace().small());
                        if ui.small_button("Copy").clicked() {
                            if let Ok(mut cb) = arboard::Clipboard::new() {
                                let _ = cb.set_text(h.clone());
                            }
                        }
                    });
                } else if dlg.hashing {
                    ui.label("Computing...");
                } else if ui.small_button("Compute SHA-256").clicked() {
                    hash = true;
                }
                ui.end_row();
            });
            ui.add_space(8.0);
            if ui.button("Close").clicked() {
                close = true;
            }
        });
    (close, hash)
}

pub fn render_input_prompt(ctx: &egui::Context, prompt: &mut InputPrompt) -> Option<bool> {
    let mut res = None;
    egui::Window::new(&prompt.title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(&prompt.label);
            let te = ui.add(TextEdit::singleline(&mut prompt.value).desired_width(300.0));
            let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() || enter {
                    res = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    res = Some(false);
                }
            });
        });
    res
}

pub fn render_delete_confirm(ctx: &egui::Context, dlg: &DeleteConfirm) -> Option<bool> {
    let mut res = None;
    let title = if dlg.is_remote {
        "Confirm Delete on Android"
    } else {
        "Confirm Delete on PC"
    };
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(360.0);
            if dlg.protected_warning {
                ui.label(
                    RichText::new("WARNING: Target is inside a protected system/root directory!")
                        .color(Color32::from_rgb(248, 113, 113))
                        .strong(),
                );
            }
            ui.label(format!("Permanently delete {} item(s)?", dlg.targets.len()));
            ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                for t in &dlg.targets {
                    ui.label(RichText::new(t).monospace().small());
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("Delete Permanently").color(Color32::from_rgb(248, 113, 113)))
                    .clicked()
                {
                    res = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    res = Some(false);
                }
            });
        });
    res
}

pub enum WirelessAction {
    Connect(String),
    Disconnect(String),
    Pair(String, String),
}

pub fn render_wireless_dialog(
    ctx: &egui::Context,
    dlg: &mut WirelessDialog,
) -> Option<WirelessAction> {
    if !dlg.open {
        return None;
    }
    let mut act = None;
    let mut open = dlg.open;
    egui::Window::new("Wireless ADB (Pair & Connect)")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.set_min_width(360.0);
            ui.strong("Connect / Disconnect");
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut dlg.host_port)
                        .hint_text("192.168.1.50:5555")
                        .desired_width(190.0),
                );
                if ui.button("Connect").clicked() && !dlg.host_port.trim().is_empty() {
                    act = Some(WirelessAction::Connect(dlg.host_port.trim().to_string()));
                }
                if ui.button("Disconnect").clicked() && !dlg.host_port.trim().is_empty() {
                    act = Some(WirelessAction::Disconnect(dlg.host_port.trim().to_string()));
                }
            });
            ui.separator();
            ui.strong("Pair (Android 11+)");
            ui.add(
                TextEdit::singleline(&mut dlg.pair_host_port)
                    .hint_text("IP:PairingPort (e.g. 192.168.1.50:37123)")
                    .desired_width(280.0),
            );
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut dlg.pair_code)
                        .hint_text("6-digit code")
                        .desired_width(140.0),
                );
                if ui.button("Pair").clicked()
                    && !dlg.pair_host_port.trim().is_empty()
                    && !dlg.pair_code.trim().is_empty()
                {
                    act = Some(WirelessAction::Pair(
                        dlg.pair_host_port.trim().to_string(),
                        dlg.pair_code.trim().to_string(),
                    ));
                }
            });
            if !dlg.status.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(&dlg.status).small().color(Color32::from_rgb(56, 189, 248)));
            }
        });
    dlg.open = open;
    act
}

/// Returns `true` if user clicked Save.
pub fn render_settings_dialog(ctx: &egui::Context, dlg: &mut SettingsDialog) -> bool {
    if !dlg.open {
        return false;
    }
    let mut saved = false;
    let mut open = dlg.open;
    let mut close_from_btn = false;
    egui::Window::new("Settings")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.set_min_width(430.0);
            egui::Grid::new("settings_grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label("Custom adb.exe path:");
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut dlg.draft.adb_path).desired_width(200.0).hint_text("Auto-detect"));
                    if ui.small_button("Browse").clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Executable", &["exe"]).pick_file() {
                            dlg.draft.adb_path = p.to_string_lossy().to_string();
                        }
                    }
                });
                ui.end_row();

                ui.label("ADB Host : Port:");
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut dlg.draft.adb_host).desired_width(120.0));
                    ui.add(egui::DragValue::new(&mut dlg.draft.adb_port).range(1..=65535));
                });
                ui.end_row();

                ui.label("Theme:");
                egui::ComboBox::from_id_salt("set_theme")
                    .selected_text(dlg.draft.theme.label())
                    .show_ui(ui, |ui| {
                        for mode in ThemeMode::ALL {
                            ui.selectable_value(&mut dlg.draft.theme, mode, mode.label());
                        }
                    });
                ui.end_row();

                ui.label("UI Font Scale:");
                let mut pct = (dlg.draft.ui_scale * 100.0).round();
                if ui.add(egui::Slider::new(&mut pct, 85.0..=140.0).suffix("%")).changed() {
                    dlg.draft.ui_scale = pct / 100.0;
                }
                ui.end_row();

                ui.label("CRT Filter:");
                egui::ComboBox::from_id_salt("set_crt")
                    .selected_text(dlg.draft.crt_mode.label())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut dlg.draft.crt_mode, CrtMode::Off, "Off");
                        ui.selectable_value(&mut dlg.draft.crt_mode, CrtMode::Static, "Static");
                        ui.selectable_value(&mut dlg.draft.crt_mode, CrtMode::Animated, "Animated");
                    });
                ui.end_row();

                ui.label("Transfer concurrency:");
                ui.add(egui::Slider::new(&mut dlg.draft.transfer_concurrency, 1..=4));
                ui.end_row();

                ui.label("Local I/O buffer (KiB):");
                ui.add(egui::Slider::new(&mut dlg.draft.io_buffer_kib, 64..=512).step_by(64.0));
                ui.end_row();

                ui.label("Socket timeout (sec):");
                ui.add(egui::Slider::new(&mut dlg.draft.socket_timeout_secs, 5..=120));
                ui.end_row();

                ui.label("Default conflict policy:");
                egui::ComboBox::from_id_salt("set_conflict")
                    .selected_text(format!("{:?}", dlg.draft.default_conflict_policy))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut dlg.draft.default_conflict_policy, ConflictPolicy::Ask, "Ask");
                        ui.selectable_value(&mut dlg.draft.default_conflict_policy, ConflictPolicy::Overwrite, "Overwrite");
                        ui.selectable_value(&mut dlg.draft.default_conflict_policy, ConflictPolicy::Skip, "Skip");
                        ui.selectable_value(&mut dlg.draft.default_conflict_policy, ConflictPolicy::Rename, "Auto-Rename");
                    });
                ui.end_row();

                ui.label("Tar Turbo Mode (push):");
                ui.checkbox(&mut dlg.draft.tar_turbo_enabled, "Batch many small files");
                ui.end_row();

                ui.label("Tar min files / max avg KiB:");
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut dlg.draft.tar_turbo_min_files).range(8..=10000));
                    ui.label("files /");
                    ui.add(egui::DragValue::new(&mut dlg.draft.tar_turbo_max_avg_kib).range(4..=4096));
                    ui.label("KiB");
                });
                ui.end_row();

                ui.label("Terminal / Logcat max lines:");
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut dlg.draft.terminal_max_lines).range(500..=100000));
                    ui.label("/");
                    ui.add(egui::DragValue::new(&mut dlg.draft.logcat_max_lines).range(500..=100000));
                });
                ui.end_row();

                ui.label("Auto-verify SHA-256:");
                ui.checkbox(&mut dlg.draft.auto_verify_sha256, "Verify each transfer after completion");
                ui.end_row();

                ui.label("Bandwidth limit (MiB/s):");
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut dlg.draft.bandwidth_limit_mibs).range(0.0..=1000.0).speed(0.1));
                    ui.label(RichText::new("0 = unlimited").small().weak());
                });
                ui.end_row();

                ui.label("Browser mode:");
                ui.checkbox(&mut dlg.draft.dual_remote, "Dual-Remote panes (Android / Android)");
                ui.end_row();
            });

            ui.separator();
            egui::CollapsingHeader::new("Bookmarks (Android)").default_open(false).show(ui, |ui| {
                editable_string_list(ui, &mut dlg.draft.bookmarks, "bookmark");
            });
            egui::CollapsingHeader::new("Root Bookmarks").default_open(false).show(ui, |ui| {
                editable_string_list(ui, &mut dlg.draft.root_bookmarks, "root bookmark");
            });
            egui::CollapsingHeader::new("Terminal Snippets").default_open(false).show(ui, |ui| {
                editable_snippets(ui, &mut dlg.draft.snippets);
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save Settings").clicked() {
                    dlg.draft.clamp_tunables();
                    saved = true;
                    close_from_btn = true;
                }
                if ui.button("Cancel").clicked() {
                    close_from_btn = true;
                }
            });
        });
    dlg.open = open && !close_from_btn;
    saved
}


fn editable_string_list(ui: &mut egui::Ui, list: &mut Vec<String>, label: &str) {
    let mut remove_idx: Option<usize> = None;
    let mut move_up: Option<usize> = None;
    let mut move_down: Option<usize> = None;
    let mut add_new = false;
    let mut new_val = String::new();
    let _ = &mut new_val;
    let len = list.len();
    for i in 0..len {
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut list[i]).desired_width(280.0));
            if ui.add_enabled(i > 0, egui::Button::new("^")).clicked() {
                move_up = Some(i);
            }
            if ui.add_enabled(i + 1 < len, egui::Button::new("v")).clicked() {
                move_down = Some(i);
            }
            if ui.small_button("x").clicked() {
                remove_idx = Some(i);
            }
        });
    }
    if ui.button(format!("+ Add {label}")).clicked() {
        list.push(String::new());
        add_new = true;
    }
    let _ = add_new;
    if let Some(i) = remove_idx {
        list.remove(i);
    }
    if let Some(i) = move_up {
        list.swap(i, i - 1);
    }
    if let Some(i) = move_down {
        list.swap(i, i + 1);
    }
}

fn editable_snippets(ui: &mut egui::Ui, list: &mut Vec<crate::config::Snippet>) {
    let mut remove_idx: Option<usize> = None;
    let mut move_up: Option<usize> = None;
    let mut move_down: Option<usize> = None;
    let len = list.len();
    for i in 0..len {
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut list[i].label).desired_width(120.0).hint_text("label"));
            ui.add(TextEdit::singleline(&mut list[i].command).desired_width(230.0).hint_text("command"));
            if ui.add_enabled(i > 0, egui::Button::new("^")).clicked() {
                move_up = Some(i);
            }
            if ui.add_enabled(i + 1 < len, egui::Button::new("v")).clicked() {
                move_down = Some(i);
            }
            if ui.small_button("x").clicked() {
                remove_idx = Some(i);
            }
        });
    }
    if ui.button("+ Add snippet").clicked() {
        list.push(crate::config::Snippet { label: "new".into(), command: String::new() });
    }
    if let Some(i) = remove_idx {
        list.remove(i);
    }
    if let Some(i) = move_up {
        list.swap(i, i - 1);
    }
    if let Some(i) = move_down {
        list.swap(i, i + 1);
    }
}
