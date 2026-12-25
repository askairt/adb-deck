use crate::adb::apps::{PackageEntry, parse_pm_list_f, parse_pm_package_names};
use egui::{Color32, RichText, TextEdit};
use egui_extras::{Column, TableBuilder};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFilter {
    All,
    User,
    System,
}

#[derive(Debug, Clone)]
pub enum AppPendingConfirm {
    ClearData(String),
    Uninstall { package: String, is_system: bool },
}

pub enum AppsAction {
    Load,
    ExtractApk { package: String, apk_path: String },
    ForceStop(String),
    ClearData(String),
    SetEnabled { package: String, enable: bool },
    Uninstall { package: String, is_system: bool },
    BackupDataRoot(String),
}

#[derive(Default)]
pub struct AppsPanelState {
    pub packages: Vec<PackageEntry>,
    pub filter: String,
    pub filter_mode: Option<PackageFilter>,
    pub loading: bool,
    pub status: String,
    pub confirm: Option<AppPendingConfirm>,
}

impl AppsPanelState {
    pub fn filter_mode(&self) -> PackageFilter {
        self.filter_mode.unwrap_or(PackageFilter::All)
    }

    pub fn apply_outputs(&mut self, all_out: &str, sys_out: &str) {
        let sys: std::collections::HashSet<String> =
            parse_pm_package_names(sys_out).into_iter().collect();
        let mut pkgs = parse_pm_list_f(all_out);
        for p in &mut pkgs {
            if sys.contains(&p.package) {
                p.is_system = true;
            }
        }
        self.packages = pkgs;
        self.loading = false;
    }
}

pub fn apps_panel_ui(
    ui: &mut egui::Ui,
    state: &mut AppsPanelState,
    has_device: bool,
    root_mode: bool,
) -> Option<AppsAction> {
    let mut action = None;
    if !has_device {
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new("Connect an Android device to manage installed apps.").weak());
        });
        return None;
    }

    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(!state.loading, egui::Button::new(if state.loading { "Loading..." } else { "Load Packages" }))
            .clicked()
        {
            state.loading = true;
            action = Some(AppsAction::Load);
        }
        ui.separator();
        let cur = state.filter_mode();
        for (mode, label) in [
            (PackageFilter::All, "All"),
            (PackageFilter::User, "User"),
            (PackageFilter::System, "System"),
        ] {
            if ui.selectable_label(cur == mode, label).clicked() {
                state.filter_mode = Some(mode);
            }
        }
        ui.add(
            TextEdit::singleline(&mut state.filter)
                .desired_width(200.0)
                .hint_text("Search package..."),
        );
        ui.label(RichText::new(format!("{} packages", state.packages.len())).weak().small());
        if !state.status.is_empty() {
            ui.separator();
            ui.label(RichText::new(&state.status).small().color(Color32::from_rgb(56, 189, 248)));
        }
    });

    let fl = state.filter.to_lowercase();
    let mode = state.filter_mode();
    let filtered: Vec<&PackageEntry> = state
        .packages
        .iter()
        .filter(|p| {
            let mode_ok = match mode {
                PackageFilter::All => true,
                PackageFilter::User => !p.is_system,
                PackageFilter::System => p.is_system,
            };
            mode_ok && (fl.is_empty() || p.package.to_lowercase().contains(&fl))
        })
        .collect();

    TableBuilder::new(ui)
        .id_salt("apps_table")
        .striped(true)
        .resizable(true)
        .column(Column::initial(230.0).at_least(120.0))
        .column(Column::exact(64.0))
        .column(Column::remainder().at_least(180.0))
        .column(Column::exact(430.0))
        .header(26.0, |mut h| {
            for t in ["Package", "Type", "APK Path", "Actions"] {
                h.col(|ui| {
                    ui.strong(t);
                });
            }
        })
        .body(|body| {
            body.rows(26.0, filtered.len(), |mut row| {
                let p = filtered[row.index()];
                row.col(|ui| {
                    ui.label(RichText::new(&p.package).small().monospace())
                        .on_hover_text(&p.package);
                });
                row.col(|ui| {
                    let (t, c) = if p.is_system {
                        ("SYS", Color32::from_rgb(251, 191, 36))
                    } else {
                        ("USER", Color32::from_rgb(74, 222, 128))
                    };
                    ui.label(RichText::new(t).small().strong().color(c));
                });
                row.col(|ui| {
                    ui.label(RichText::new(&p.apk_path).small().weak())
                        .on_hover_text(&p.apk_path);
                });
                row.col(|ui| {
                    ui.horizontal(|ui| {
                        if ui.small_button("Extract").on_hover_text("Pull APK to local pane").clicked() {
                            action = Some(AppsAction::ExtractApk {
                                package: p.package.clone(),
                                apk_path: p.apk_path.clone(),
                            });
                        }
                        if ui.small_button("Stop").clicked() {
                            action = Some(AppsAction::ForceStop(p.package.clone()));
                        }
                        if ui.small_button("Clear").clicked() {
                            state.confirm = Some(AppPendingConfirm::ClearData(p.package.clone()));
                        }
                        if ui.small_button("Uninstall").clicked() {
                            state.confirm = Some(AppPendingConfirm::Uninstall {
                                package: p.package.clone(),
                                is_system: p.is_system,
                            });
                        }
                        if root_mode && ui.small_button("Backup").on_hover_text("tar data dir (root)").clicked() {
                            action = Some(AppsAction::BackupDataRoot(p.package.clone()));
                        }
                        ui.menu_button("More", |ui| {
                            if ui.button("Disable").clicked() {
                                action = Some(AppsAction::SetEnabled {
                                    package: p.package.clone(),
                                    enable: false,
                                });
                                ui.close_menu();
                            }
                            if ui.button("Enable").clicked() {
                                action = Some(AppsAction::SetEnabled {
                                    package: p.package.clone(),
                                    enable: true,
                                });
                                ui.close_menu();
                            }
                        });
                    });
                });
            });
        });

    if let Some(confirm) = state.confirm.clone() {
        let mut close = false;
        let title = match &confirm {
            AppPendingConfirm::ClearData(_) => "Confirm Clear App Data",
            AppPendingConfirm::Uninstall { .. } => "Confirm Uninstall",
        };
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ui.ctx(), |ui| match &confirm {
                AppPendingConfirm::ClearData(pkg) => {
                    ui.label(format!("Clear ALL app data and cache for {pkg}?"));
                    ui.horizontal(|ui| {
                        if ui.button("Clear Data").clicked() {
                            action = Some(AppsAction::ClearData(pkg.clone()));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
                AppPendingConfirm::Uninstall { package, is_system } => {
                    ui.label(format!("Uninstall {package}?"));
                    if *is_system {
                        ui.label(
                            RichText::new("System app: will attempt removal for user 0 only.")
                                .small()
                                .color(Color32::from_rgb(251, 191, 36)),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .button(RichText::new("Uninstall").color(Color32::from_rgb(248, 113, 113)))
                            .clicked()
                        {
                            action = Some(AppsAction::Uninstall {
                                package: package.clone(),
                                is_system: *is_system,
                            });
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
            });
        if close {
            state.confirm = None;
        }
    }

    action
}
