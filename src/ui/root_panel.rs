use crate::adb::apps::ModuleInfo;
use crate::adb::root::{MountEntry, RootInfo};
use egui::{Color32, RichText, TextEdit};
use egui_extras::{Column, TableBuilder};

pub enum RootPanelAction {
    ProbeRoot,
    ToggleAdbdRoot(bool),
    RefreshMounts,
    Remount { mount_point: String, rw: bool },
    SetSelinux(bool),
    Reboot(String),
    LoadModules,
    ToggleModule { path: String, disable: bool },
    InstallModuleZip(String),
}

pub struct RootPanelState {
    pub info: RootInfo,
    pub mounts: Vec<MountEntry>,
    pub mount_filter: String,
    pub confirm_selinux_permissive: bool,
    pub status_msg: String,
    pub modules: Vec<ModuleInfo>,
    pub modules_loaded: bool,
}

impl Default for RootPanelState {
    fn default() -> Self {
        Self {
            info: RootInfo::default(),
            mounts: Vec::new(),
            mount_filter: String::new(),
            confirm_selinux_permissive: false,
            status_msg: String::new(),
            modules: Vec::new(),
            modules_loaded: false,
        }
    }
}

pub fn root_panel_ui(
    ui: &mut egui::Ui,
    state: &mut RootPanelState,
    has_device: bool,
) -> Option<RootPanelAction> {
    let mut action = None;
    if !has_device {
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new("Connect an Android device to inspect root capabilities and mounts.").weak());
        });
        return None;
    }

    ui.horizontal_wrapped(|ui| {
        let root_color = if state.info.kind.is_rooted() {
            Color32::from_rgb(245, 158, 11)
        } else {
            ui.visuals().weak_text_color()
        };
        ui.label(
            RichText::new(format!("Root: {}", state.info.kind.label()))
                .color(root_color)
                .strong(),
        );
        if let Some(ver) = &state.info.version {
            ui.label(RichText::new(format!("({ver})")).small().weak());
        }
        ui.separator();
        let se_color = if state.info.selinux.eq_ignore_ascii_case("Enforcing") {
            Color32::from_rgb(74, 222, 128)
        } else if state.info.selinux.eq_ignore_ascii_case("Permissive") {
            Color32::from_rgb(248, 113, 113)
        } else {
            ui.visuals().weak_text_color()
        };
        ui.label(RichText::new(format!("SELinux: {}", state.info.selinux)).color(se_color).strong());
        ui.separator();
        ui.label(
            RichText::new(format!(
                "Android {} (API {}) | {} | {}",
                state.info.android_version,
                state.info.sdk_int,
                state.info.abi,
                state.info.model
            ))
            .small(),
        );
    });

    ui.horizontal_wrapped(|ui| {
        if ui.button("Re-probe Root").clicked() {
            action = Some(RootPanelAction::ProbeRoot);
        }
        if ui.button("Refresh Mounts").clicked() {
            action = Some(RootPanelAction::RefreshMounts);
        }
        if !state.info.adbd_is_root {
            if ui.button("Try adb root").clicked() {
                action = Some(RootPanelAction::ToggleAdbdRoot(true));
            }
        } else if ui.button("adb unroot").clicked() {
            action = Some(RootPanelAction::ToggleAdbdRoot(false));
        }
        if state.info.kind.is_rooted() {
            ui.separator();
            if state.info.selinux.eq_ignore_ascii_case("Enforcing") {
                if ui.button(RichText::new("Set SELinux Permissive").color(Color32::from_rgb(245, 158, 11))).clicked() {
                    state.confirm_selinux_permissive = true;
                }
            } else if ui.button("Set SELinux Enforcing").clicked() {
                action = Some(RootPanelAction::SetSelinux(true));
            }
        }
        ui.separator();
        ui.menu_button("Reboot...", |ui| {
            for (lbl, target) in [
                ("System", ""),
                ("Recovery", "recovery"),
                ("Bootloader", "bootloader"),
                ("Fastbootd", "fastboot"),
            ] {
                if ui.button(lbl).clicked() {
                    action = Some(RootPanelAction::Reboot(target.to_string()));
                    ui.close_menu();
                }
            }
        });
    });

    if !state.status_msg.is_empty() {
        ui.label(RichText::new(&state.status_msg).small().color(Color32::from_rgb(56, 189, 248)));
    }

    // Toolbox capabilities badges
    ui.horizontal_wrapped(|ui| {
        for (name, present) in [
            ("busybox", state.info.has_busybox),
            ("toybox", state.info.has_toybox),
            ("tar", state.info.has_tar),
            ("sha256sum", state.info.has_sha256sum),
        ] {
            let col = if present {
                Color32::from_rgb(74, 222, 128)
            } else {
                ui.visuals().weak_text_color()
            };
            ui.label(RichText::new(format!("{} {}", if present { "✓" } else { "×" }, name)).small().color(col));
        }
        if let Some(su) = &state.info.su_path {
            ui.label(RichText::new(format!("su: {su}")).small().weak());
        }
    });

    if state.confirm_selinux_permissive {
        egui::Window::new("Confirm SELinux Permissive")
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.label("Setting SELinux to Permissive lowers system security until reboot.");
                ui.horizontal(|ui| {
                    if ui.button("Set Permissive").clicked() {
                        action = Some(RootPanelAction::SetSelinux(false));
                        state.confirm_selinux_permissive = false;
                    }
                    if ui.button("Cancel").clicked() {
                        state.confirm_selinux_permissive = false;
                    }
                });
            });
    }

    ui.separator();
    ui.horizontal(|ui| {
        ui.strong("Mounts & Partitions");
        ui.add(
            TextEdit::singleline(&mut state.mount_filter)
                .desired_width(200.0)
                .hint_text("Filter mount point / fs..."),
        );
        ui.label(RichText::new(format!("{} mounts", state.mounts.len())).weak().small());
    });

    let fl = state.mount_filter.to_lowercase();
    let filtered: Vec<&MountEntry> = state
        .mounts
        .iter()
        .filter(|m| {
            fl.is_empty()
                || m.mount_point.to_lowercase().contains(&fl)
                || m.fs_type.to_lowercase().contains(&fl)
                || m.device.to_lowercase().contains(&fl)
        })
        .collect();

    TableBuilder::new(ui)
        .id_salt("mounts_table")
        .striped(true)
        .resizable(true)
        .column(Column::initial(170.0).at_least(90.0))
        .column(Column::initial(220.0).at_least(100.0))
        .column(Column::exact(80.0))
        .column(Column::exact(52.0))
        .column(Column::remainder().at_least(100.0))
        .column(Column::exact(96.0))
        .header(26.0, |mut h| {
            for t in ["Mount Point", "Device", "FS", "Mode", "Options", "Remount"] {
                h.col(|ui| {
                    ui.strong(t);
                });
            }
        })
        .body(|body| {
            body.rows(26.0, filtered.len(), |mut row| {
                let m = filtered[row.index()];
                row.col(|ui| {
                    ui.label(RichText::new(&m.mount_point).small().monospace())
                        .on_hover_text(&m.mount_point);
                });
                row.col(|ui| {
                    ui.label(RichText::new(&m.device).small().monospace())
                        .on_hover_text(&m.device);
                });
                row.col(|ui| {
                    ui.label(RichText::new(&m.fs_type).small());
                });
                row.col(|ui| {
                    let (t, c) = if m.read_write {
                        ("RW", Color32::from_rgb(245, 158, 11))
                    } else {
                        ("RO", ui.visuals().weak_text_color())
                    };
                    ui.label(RichText::new(t).small().strong().color(c));
                });
                row.col(|ui| {
                    ui.label(RichText::new(&m.options).small().weak())
                        .on_hover_text(&m.options);
                });
                row.col(|ui| {
                    if state.info.kind.is_rooted() {
                        if m.read_write {
                            if ui.small_button("Mount RO").clicked() {
                                action = Some(RootPanelAction::Remount {
                                    mount_point: m.mount_point.clone(),
                                    rw: false,
                                });
                            }
                        } else if ui.small_button("Mount RW").clicked() {
                            action = Some(RootPanelAction::Remount {
                                mount_point: m.mount_point.clone(),
                                rw: true,
                            });
                        }
                    } else {
                        ui.label(RichText::new("No root").small().weak());
                    }
                });
            });
        });

    if state.info.kind.is_rooted() {
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong("Root Module Manager");
            ui.label(RichText::new("(/data/adb/modules - Magisk / KernelSU / APatch)").small().weak());
            if ui.button("Load Modules").clicked() {
                action = Some(RootPanelAction::LoadModules);
                state.modules_loaded = true;
            }
            if ui.button("Install Module .zip...").clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Module Zip", &["zip"])
                    .pick_file()
                {
                    action = Some(RootPanelAction::InstallModuleZip(p.to_string_lossy().to_string()));
                }
            }
        });
        if !state.modules_loaded {
            ui.label(RichText::new("Click Load Modules to inspect installed root modules.").weak().small());
        } else if state.modules.is_empty() {
            ui.label(RichText::new("No modules found (or session not rooted).").weak().small());
        } else {
            for m in &state.modules {
                ui.horizontal_wrapped(|ui| {
                    let (st_lbl, st_col) = if m.enabled {
                        ("ENABLED", Color32::from_rgb(74, 222, 128))
                    } else {
                        ("DISABLED", Color32::from_rgb(248, 113, 113))
                    };
                    ui.label(RichText::new(st_lbl).small().strong().color(st_col));
                    ui.label(RichText::new(&m.name).strong().small());
                    if !m.version.is_empty() {
                        ui.label(RichText::new(format!("v{}", m.version)).small().weak());
                    }
                    if !m.author.is_empty() {
                        ui.label(RichText::new(format!("by {}", m.author)).small().weak());
                    }
                    ui.monospace(m.id.as_str());
                    if ui.small_button(if m.enabled { "Disable" } else { "Enable" }).clicked() {
                        action = Some(RootPanelAction::ToggleModule {
                            path: m.path.clone(),
                            disable: m.enabled,
                        });
                    }
                });
                if !m.description.is_empty() {
                    ui.label(RichText::new(&m.description).small().weak());
                }
            }
            ui.label(RichText::new("Module changes take effect after a reboot.").small().weak());
        }
    }

    action
}
