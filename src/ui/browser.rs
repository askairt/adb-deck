use crate::adb::{format_bytes, format_mode, parent_remote, RemoteEntry};
use crate::ui::theme::{draw_pill_badge, file_badge, Palette};
use chrono::{DateTime, Local, TimeZone};
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, TextEdit};
use egui_extras::{Column, TableBuilder};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortCol {
    Name,
    Size,
    Modified,
}

#[derive(Debug, Clone)]
pub struct LocalEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
}

pub enum LocalAction {
    Navigate(PathBuf),
    Refresh,
    PushSelected(Vec<String>),
    NewFolder,
    Rename(PathBuf, String),
    Delete(Vec<PathBuf>),
    Properties(LocalEntry),
    InstallApk(PathBuf),
    Preview(LocalEntry),
    BatchRename(Vec<PathBuf>),
}

pub struct LocalPane {
    pub path: PathBuf,
    pub path_input: String,
    pub entries: Vec<LocalEntry>,
    pub selected: HashSet<PathBuf>,
    last_clicked: Option<usize>,
    pub filter: String,
    pub sort_col: SortCol,
    pub sort_asc: bool,
    pub history_back: Vec<PathBuf>,
    pub history_fwd: Vec<PathBuf>,
    pub loading: bool,
    pub error: Option<String>,
    pub drives: Vec<PathBuf>,
    pub tabs: Vec<String>,
    pub active_tab: usize,
}

impl LocalPane {
    pub fn new(start: &str) -> Self {
        let p = PathBuf::from(start);
        let default_root = if cfg!(windows) {
            PathBuf::from("C:\\")
        } else {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|d| d.is_dir())
                .unwrap_or_else(|| PathBuf::from("/"))
        };
        let path = if p.is_dir() { p } else { default_root };
        let path_input = path.to_string_lossy().to_string();
        let drives = list_local_roots();
        let tabs = vec![path_input.clone()];
        Self {
            path,
            path_input,
            entries: Vec::new(),
            selected: HashSet::new(),
            last_clicked: None,
            filter: String::new(),
            sort_col: SortCol::Name,
            sort_asc: true,
            history_back: Vec::new(),
            history_fwd: Vec::new(),
            loading: false,
            error: None,
            drives,
            tabs,
            active_tab: 0,
        }
    }

    pub fn note_navigated(&mut self, path: &Path) {
        let ps = path.to_string_lossy().to_string();
        if self.active_tab < self.tabs.len() {
            self.tabs[self.active_tab] = ps.clone();
        } else if self.tabs.is_empty() {
            self.tabs.push(ps);
            self.active_tab = 0;
        }
    }



    pub fn sort_entries(&mut self) {
        let col = self.sort_col;
        let asc = self.sort_asc;
        self.entries.sort_by(|a, b| {
            let dir_cmp = b.is_dir.cmp(&a.is_dir);
            if dir_cmp != std::cmp::Ordering::Equal {
                return dir_cmp;
            }
            let ord = match col {
                SortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortCol::Size => a.size.cmp(&b.size),
                SortCol::Modified => a.mtime.cmp(&b.mtime),
            };
            if asc { ord } else { ord.reverse() }
        });
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        show_hidden: bool,
        has_device: bool,
        pal: Palette,
        disk: crate::adb::apps::DiskSpace,
    ) -> Option<LocalAction> {
        let mut action = None;

        // Directory tabs
        {
            let mut switch_to: Option<usize> = None;
            let mut close_idx: Option<usize> = None;
            let mut add_tab = false;
            let labels: Vec<String> = self
                .tabs
                .iter()
                .map(|t| {
                    Path::new(t)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| t.clone())
                })
                .collect();
            ui.horizontal_wrapped(|ui| {
                for (i, lbl) in labels.iter().enumerate() {
                    let active = i == self.active_tab;
                    let resp = ui.selectable_label(active, RichText::new(lbl).small());
                    if resp.clicked() {
                        switch_to = Some(i);
                    }
                    if self.tabs.len() > 1 && ui.small_button("x").clicked() {
                        close_idx = Some(i);
                    }
                }
                if ui.small_button("+").on_hover_text("New tab at current folder").clicked() {
                    add_tab = true;
                }
            });
            if let Some(i) = close_idx {
                self.tabs.remove(i);
                if self.active_tab >= self.tabs.len() {
                    self.active_tab = self.tabs.len().saturating_sub(1);
                }
                if i <= self.active_tab && self.active_tab > 0 {
                    self.active_tab -= 1;
                }
                let p = PathBuf::from(&self.tabs[self.active_tab]);
                action = Some(LocalAction::Navigate(p));
            } else if let Some(i) = switch_to {
                self.active_tab = i;
                let p = PathBuf::from(&self.tabs[i]);
                action = Some(LocalAction::Navigate(p));
            } else if add_tab {
                let cur = self.path.to_string_lossy().to_string();
                self.tabs.push(cur);
                self.active_tab = self.tabs.len() - 1;
            }
        }

        // Header strip (matches Android Device header height & disk bar placement)
        ui.horizontal(|ui| {
            ui.add(
                egui::Label::new(
                    RichText::new("PC Local")
                        .font(egui::FontId::new(14.5, crate::ui::theme::semibold_family()))
                        .color(pal.success),
                )
                .selectable(false),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(RichText::new(format!("{} items", self.entries.len())).color(pal.text_muted))
                        .selectable(false),
                );
                if disk.total > 0 {
                    ui.add(
                        egui::ProgressBar::new((disk.used as f32 / disk.total as f32).clamp(0.0, 1.0))
                            .desired_width(76.0)
                            .desired_height(8.0),
                    )
                    .on_hover_text(format!("{} / {} used", format_bytes(disk.used), format_bytes(disk.total)));
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Free {}", format_bytes(disk.free)))
                                .small()
                                .color(pal.text_muted),
                        )
                        .selectable(false),
                    );
                }
            });
        });

        // Drive pills row (aligns cleanly with Android Device bookmarks row)
        ui.horizontal_wrapped(|ui| {
            for drv in &self.drives {
                let lbl = drv.to_string_lossy();
                let short = lbl.trim_end_matches('\\');
                let active = self.path.starts_with(drv);
                let btn = egui::Button::new(
                    RichText::new(short)
                        .small()
                        .color(if active { pal.accent } else { pal.text_secondary }),
                )
                .fill(if active { pal.accent_soft } else { pal.bg_elevated })
                .stroke(if active {
                    Stroke::new(1.0_f32, pal.accent)
                } else {
                    Stroke::new(1.0_f32, pal.border)
                })
                .corner_radius(CornerRadius::same(12))
                .min_size(egui::vec2(0.0, 22.0));
                if ui.add(btn).clicked() {
                    action = Some(LocalAction::Navigate(drv.clone()));
                }
            }
        });

        ui.add_space(2.0);

        // Navigation + path bar
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.history_back.is_empty(), egui::Button::new("<-")).on_hover_text("Back").clicked() {
                if let Some(prev) = self.history_back.pop() {
                    self.history_fwd.push(self.path.clone());
                    action = Some(LocalAction::Navigate(prev));
                }
            }
            if ui.add_enabled(!self.history_fwd.is_empty(), egui::Button::new("->")).on_hover_text("Forward").clicked() {
                if let Some(next) = self.history_fwd.pop() {
                    self.history_back.push(self.path.clone());
                    action = Some(LocalAction::Navigate(next));
                }
            }
            if ui.button("Up").clicked() {
                if let Some(parent) = self.path.parent() {
                    let p = parent.to_path_buf();
                    self.history_back.push(self.path.clone());
                    self.history_fwd.clear();
                    action = Some(LocalAction::Navigate(p));
                }
            }
            if ui.button("Refresh").clicked() {
                action = Some(LocalAction::Refresh);
            }
            let te = ui.add_sized(
                [ui.available_width() - 2.0, 26.0],
                TextEdit::singleline(&mut self.path_input)
                    .font(egui::TextStyle::Monospace)
                    .margin(Margin::symmetric(8, 5)),
            );
            if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let target = PathBuf::from(self.path_input.trim());
                self.history_back.push(self.path.clone());
                self.history_fwd.clear();
                action = Some(LocalAction::Navigate(target));
            }
        });

        // Actions + filter
        ui.horizontal(|ui| {
            let can_push = has_device && !self.selected.is_empty();
            let push_btn = egui::Button::new(RichText::new("Push ->").color(if can_push { pal.accent } else { pal.text_muted }))
                .fill(if can_push { pal.accent_soft } else { pal.bg_elevated });
            if ui.add_enabled(can_push, push_btn).clicked() {
                let paths = self.selected.iter().map(|p| p.to_string_lossy().to_string()).collect();
                action = Some(LocalAction::PushSelected(paths));
            }
            if ui.button("+ Folder").clicked() {
                action = Some(LocalAction::NewFolder);
            }
            if ui.add_enabled(!self.selected.is_empty(), egui::Button::new("Delete")).clicked() {
                let paths = self.selected.iter().cloned().collect();
                action = Some(LocalAction::Delete(paths));
            }
            ui.add_sized(
                [ui.available_width().max(100.0), 26.0],
                TextEdit::singleline(&mut self.filter)
                    .hint_text("Filter files...")
                    .margin(Margin::symmetric(8, 5)),
            );
        });

        if let Some(err) = &self.error {
            ui.label(RichText::new(err).color(pal.danger));
        }
        if self.loading {
            ui.label(RichText::new("Loading directory...").color(pal.text_muted));
        }
        ui.add_space(4.0);

        let fl = self.filter.to_lowercase();
        let visible: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                (show_hidden || !e.name.starts_with('.'))
                    && (fl.is_empty() || e.name.to_lowercase().contains(&fl))
            })
            .map(|(i, _)| i)
            .collect();

        let ctrl_down = ui.input(|i| i.modifiers.ctrl);
        let shift_down = ui.input(|i| i.modifiers.shift);
        let default_text_color = pal.text_primary;
        let muted_color = pal.text_muted;
        let secondary_color = pal.text_secondary;
        let dark = pal.dark;

        let avail_w = ui.available_width().max(260.0);
        let name_init = (avail_w - 250.0).max(150.0);
        let name_max = (avail_w - 150.0).max(180.0);

        ui.push_id("local_file_table_scope", |ui| {
        TableBuilder::new(ui)
            .id_salt("local_tbl_v4")
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            .column(Column::initial(name_init).range(100.0..=name_max).clip(true))
            .column(Column::initial(88.0).range(56.0..=160.0).clip(true))
            .column(Column::remainder().at_least(110.0).clip(true))
            .header(28.0, |mut h| {
                h.col(|ui| {
                    ui.horizontal_centered(|ui| {
                        if ui.selectable_label(false, RichText::new(sort_hdr("Name", SortCol::Name, self.sort_col, self.sort_asc)).color(secondary_color).font(egui::FontId::new(12.5, crate::ui::theme::semibold_family()))).clicked() {
                            toggle_sort(&mut self.sort_col, &mut self.sort_asc, SortCol::Name);
                            self.sort_entries();
                        }
                    });
                });
                h.col(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.selectable_label(false, RichText::new(sort_hdr("Size", SortCol::Size, self.sort_col, self.sort_asc)).color(secondary_color).font(egui::FontId::new(12.5, crate::ui::theme::semibold_family()))).clicked() {
                            toggle_sort(&mut self.sort_col, &mut self.sort_asc, SortCol::Size);
                            self.sort_entries();
                        }
                    });
                });
                h.col(|ui| {
                    ui.horizontal_centered(|ui| {
                        if ui.selectable_label(false, RichText::new(sort_hdr("Modified", SortCol::Modified, self.sort_col, self.sort_asc)).color(secondary_color).font(egui::FontId::new(12.5, crate::ui::theme::semibold_family()))).clicked() {
                            toggle_sort(&mut self.sort_col, &mut self.sort_asc, SortCol::Modified);
                            self.sort_entries();
                        }
                    });
                });
            })
            .body(|body| {
                body.rows(28.0, visible.len(), |mut row| {
                    let vis_idx = row.index();
                    let ent = self.entries[visible[vis_idx]].clone();
                    let is_sel = self.selected.contains(&ent.path);
                    row.set_selected(is_sel);

                    let (tag, badge_fg, badge_bg) = file_badge(&ent.name, ent.is_dir, false, dark);
                    let name_color = if ent.is_dir { badge_fg } else { default_text_color };

                    let mut clicked = false;
                    let mut dbl_clicked = false;
                    let mut ctx_action = None;

                    row.col(|ui| {
                        ui.horizontal_centered(|ui| {
                            draw_pill_badge(ui, tag, badge_fg, badge_bg);
                            let lbl = ui
                                .add(
                                    egui::Label::new(RichText::new(&ent.name).color(name_color))
                                        .selectable(false)
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if lbl.clicked() {
                                clicked = true;
                            }
                            if lbl.double_clicked() {
                                dbl_clicked = true;
                            }
                            lbl.context_menu(|ui| {
                                ctx_action = local_context_menu(ui, &ent, &self.selected, has_device);
                            });
                        });
                    });

                    row.col(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let txt = if ent.is_dir {
                                "—".to_string()
                            } else {
                                format_bytes(ent.size)
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(txt).monospace().color(if ent.is_dir { muted_color } else { secondary_color }),
                                )
                                .selectable(false),
                            )
                            .on_hover_cursor(egui::CursorIcon::Default)
                            .on_hover_text(format!("{} bytes", ent.size));
                        });
                    });

                    row.col(|ui| {
                        ui.horizontal_centered(|ui| {
                            ui.add(
                                egui::Label::new(RichText::new(format_mtime(ent.mtime)).monospace().color(muted_color))
                                    .selectable(false),
                            )
                            .on_hover_cursor(egui::CursorIcon::Default);
                        });
                    });

                    if row.response().clicked() {
                        clicked = true;
                    }
                    if row.response().double_clicked() {
                        dbl_clicked = true;
                    }

                    if clicked {
                        if shift_down {
                            if let Some(last) = self.last_clicked {
                                let lo = last.min(vis_idx);
                                let hi = last.max(vis_idx);
                                for vi in lo..=hi {
                                    self.selected.insert(self.entries[visible[vi]].path.clone());
                                }
                            } else {
                                self.selected.insert(ent.path.clone());
                            }
                        } else if ctrl_down {
                            if !self.selected.remove(&ent.path) {
                                self.selected.insert(ent.path.clone());
                            }
                        } else {
                            self.selected.clear();
                            self.selected.insert(ent.path.clone());
                        }
                        self.last_clicked = Some(vis_idx);
                    }

                    if dbl_clicked {
                        if ent.is_dir {
                            self.history_back.push(self.path.clone());
                            self.history_fwd.clear();
                            action = Some(LocalAction::Navigate(ent.path.clone()));
                        } else if has_device {
                            action = Some(LocalAction::PushSelected(vec![
                                ent.path.to_string_lossy().to_string(),
                            ]));
                        }
                    }

                    if let Some(a) = ctx_action {
                        action = Some(a);
                    }
                });
            });
        });
        action
    }
}

fn local_context_menu(
    ui: &mut egui::Ui,
    ent: &LocalEntry,
    selected: &HashSet<PathBuf>,
    has_device: bool,
) -> Option<LocalAction> {
    let mut act = None;
    let targets: Vec<PathBuf> = if selected.contains(&ent.path) && selected.len() > 1 {
        selected.iter().cloned().collect()
    } else {
        vec![ent.path.clone()]
    };

    if has_device && ui.button("Push to Android").clicked() {
        act = Some(LocalAction::PushSelected(
            targets
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
        ));
        ui.close_menu();
    }
    if has_device
        && !ent.is_dir
        && ent.name.to_lowercase().ends_with(".apk")
        && ui.button("Install APK on Device").clicked()
    {
        act = Some(LocalAction::InstallApk(ent.path.clone()));
        ui.close_menu();
    }
    if ui.button("Quick Preview").clicked() {
        act = Some(LocalAction::Preview(ent.clone()));
        ui.close_menu();
    }
    if targets.len() > 1 && ui.button(format!("Batch Rename {} items...", targets.len())).clicked() {
        act = Some(LocalAction::BatchRename(targets.clone()));
        ui.close_menu();
    }
    if ui.button("Rename").clicked() {
        act = Some(LocalAction::Rename(ent.path.clone(), ent.name.clone()));
        ui.close_menu();
    }
    if ui.button("Properties / SHA-256").clicked() {
        act = Some(LocalAction::Properties(ent.clone()));
        ui.close_menu();
    }
    ui.separator();
    if ui
        .button(RichText::new("Delete").color(Color32::from_rgb(248, 113, 113)))
        .clicked()
    {
        act = Some(LocalAction::Delete(targets));
        ui.close_menu();
    }
    act
}

fn list_local_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        for letter in b'A'..=b'Z' {
            let s = format!("{}:\\", letter as char);
            let p = Path::new(&s);
            if p.exists() {
                out.push(p.to_path_buf());
            }
        }
    }
    #[cfg(not(windows))]
    {
        out.push(PathBuf::from("/"));
        if let Some(home) = std::env::var_os("HOME") {
            let h = PathBuf::from(home);
            if h.is_dir() {
                out.push(h);
            }
        }
        if let Ok(user) = std::env::var("USER") {
            let media_dir = PathBuf::from("/run/media").join(user);
            if let Ok(entries) = std::fs::read_dir(&media_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn toggle_sort(cur: &mut SortCol, asc: &mut bool, target: SortCol) {
    if *cur == target {
        *asc = !*asc;
    } else {
        *cur = target;
        *asc = true;
    }
}

fn sort_hdr(name: &str, col: SortCol, active: SortCol, asc: bool) -> String {
    if col == active {
        format!("{} {}", name, if asc { "^" } else { "v" })
    } else {
        name.to_string()
    }
}

pub fn format_mtime(ts: i64) -> String {
    if ts <= 0 {
        return "-".into();
    }
    match Local.timestamp_opt(ts, 0) {
        chrono::LocalResult::Single(dt) => format_dt(dt),
        _ => "-".into(),
    }
}

fn format_dt(dt: DateTime<Local>) -> String {
    dt.format("%Y-%m-%d %H:%M").to_string()
}

pub enum RemoteAction {
    Navigate(String),
    Refresh,
    PullSelected(Vec<String>),
    PushPicker,
    NewFolder,
    NewFile,
    Rename(String, String),
    Delete(Vec<String>),
    Chmod(RemoteEntry),
    Edit(RemoteEntry),
    Properties(RemoteEntry),
    CopyPath(String),
    CopyOrMoveOnDevice { src: String, is_move: bool },
    Preview(RemoteEntry),
    BatchRename(Vec<String>),
    GlobalSearch,
    SyncFolder,
}

pub struct RemotePane {
    pub path: String,
    pub path_input: String,
    pub entries: Vec<RemoteEntry>,
    pub selected: HashSet<String>,
    last_clicked: Option<usize>,
    pub filter: String,
    pub sort_col: SortCol,
    pub sort_asc: bool,
    pub history_back: Vec<String>,
    pub history_fwd: Vec<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub tabs: Vec<String>,
    pub active_tab: usize,
    pub table_id: String,
}

impl RemotePane {
    pub fn new_with_id(start: &str, table_id: &str) -> Self {
        Self {
            path: start.to_string(),
            path_input: start.to_string(),
            entries: Vec::new(),
            selected: HashSet::new(),
            last_clicked: None,
            filter: String::new(),
            sort_col: SortCol::Name,
            sort_asc: true,
            history_back: Vec::new(),
            history_fwd: Vec::new(),
            loading: false,
            error: None,
            tabs: vec![start.to_string()],
            active_tab: 0,
            table_id: table_id.to_string(),
        }
    }

    pub fn note_navigated(&mut self, path: &str) {
        if self.active_tab < self.tabs.len() {
            self.tabs[self.active_tab] = path.to_string();
        } else if self.tabs.is_empty() {
            self.tabs.push(path.to_string());
            self.active_tab = 0;
        }
    }

    pub fn sort_entries(&mut self) {
        let col = self.sort_col;
        let asc = self.sort_asc;
        self.entries.sort_by(|a, b| {
            let dir_cmp = b.is_dir.cmp(&a.is_dir);
            if dir_cmp != std::cmp::Ordering::Equal {
                return dir_cmp;
            }
            let ord = match col {
                SortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortCol::Size => a.size.cmp(&b.size),
                SortCol::Modified => a.mtime.cmp(&b.mtime),
            };
            if asc { ord } else { ord.reverse() }
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        bookmarks: &[String],
        root_bookmarks: &[String],
        show_hidden: bool,
        has_device: bool,
        root_mode: bool,
        pal: Palette,
        disk: crate::adb::apps::DiskSpace,
    ) -> Option<RemoteAction> {
        let mut action = None;

        // Directory tabs
        {
            let mut switch_to: Option<usize> = None;
            let mut close_idx: Option<usize> = None;
            let mut add_tab = false;
            let labels: Vec<String> = self
                .tabs
                .iter()
                .map(|t| {
                    if t == "/" {
                        "/".to_string()
                    } else {
                        crate::adb::file_name_remote(t).to_string()
                    }
                })
                .collect();
            ui.horizontal_wrapped(|ui| {
                for (i, lbl) in labels.iter().enumerate() {
                    let active = i == self.active_tab;
                    if ui.selectable_label(active, RichText::new(lbl).small()).clicked() {
                        switch_to = Some(i);
                    }
                    if self.tabs.len() > 1 && ui.small_button("x").clicked() {
                        close_idx = Some(i);
                    }
                }
                if ui.small_button("+").on_hover_text("New tab at current folder").clicked() {
                    add_tab = true;
                }
            });
            if let Some(i) = close_idx {
                self.tabs.remove(i);
                if self.active_tab >= self.tabs.len() {
                    self.active_tab = self.tabs.len().saturating_sub(1);
                }
                if i <= self.active_tab && self.active_tab > 0 {
                    self.active_tab -= 1;
                }
                action = Some(RemoteAction::Navigate(self.tabs[self.active_tab].clone()));
            } else if let Some(i) = switch_to {
                self.active_tab = i;
                action = Some(RemoteAction::Navigate(self.tabs[i].clone()));
            } else if add_tab {
                self.tabs.push(self.path.clone());
                self.active_tab = self.tabs.len() - 1;
            }
        }

        // Header strip
        ui.horizontal(|ui| {
            let title_col = if root_mode { pal.warning } else { pal.accent };
            let title = if root_mode { "Android Device" } else { "Android Device" };
            ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .font(egui::FontId::new(14.5, crate::ui::theme::semibold_family()))
                        .color(title_col),
                )
                .selectable(false),
            );
            if root_mode {
                draw_pill_badge(ui, "ROOT", pal.warning, pal.warning_soft);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(RichText::new(format!("{} items", self.entries.len())).color(pal.text_muted))
                        .selectable(false),
                );
                if disk.total > 0 {
                    ui.add(
                        egui::ProgressBar::new((disk.used as f32 / disk.total as f32).clamp(0.0, 1.0))
                            .desired_width(84.0)
                            .desired_height(8.0),
                    )
                    .on_hover_text("Android storage usage");
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Free {}", format_bytes(disk.free)))
                                .small()
                                .color(pal.text_muted),
                        )
                        .selectable(false),
                    );
                }
                if !self.selected.is_empty() {
                    draw_pill_badge(
                        ui,
                        &format!("{} selected", self.selected.len()),
                        pal.accent,
                        pal.accent_soft,
                    );
                }
            });
        });

        // Bookmarks bar
        ui.horizontal_wrapped(|ui| {
            for bm in bookmarks {
                let lbl = if bm == "/" { "/" } else { crate::adb::file_name_remote(bm) };
                let active = self.path == *bm;
                let btn = egui::Button::new(RichText::new(lbl).small().color(if active { pal.accent } else { pal.text_secondary }))
                    .fill(if active { pal.accent_soft } else { pal.bg_elevated })
                    .corner_radius(CornerRadius::same(12))
                    .min_size(egui::vec2(0.0, 22.0));
                if ui.add(btn).on_hover_text(bm).clicked() {
                    self.history_back.push(self.path.clone());
                    self.history_fwd.clear();
                    action = Some(RemoteAction::Navigate(bm.clone()));
                }
            }
            if root_mode {
                ui.separator();
                for bm in root_bookmarks {
                    let lbl = if bm == "/" { "/" } else { crate::adb::file_name_remote(bm) };
                    let btn = egui::Button::new(RichText::new(lbl).small().color(pal.warning))
                        .fill(pal.warning_soft)
                        .corner_radius(CornerRadius::same(12))
                        .min_size(egui::vec2(0.0, 22.0));
                    if ui.add(btn).on_hover_text(bm).clicked() {
                        self.history_back.push(self.path.clone());
                        self.history_fwd.clear();
                        action = Some(RemoteAction::Navigate(bm.clone()));
                    }
                }
            }
        });

        // Navigation + path bar
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.history_back.is_empty(), egui::Button::new("<-")).on_hover_text("Back").clicked() {
                if let Some(prev) = self.history_back.pop() {
                    self.history_fwd.push(self.path.clone());
                    action = Some(RemoteAction::Navigate(prev));
                }
            }
            if ui.add_enabled(!self.history_fwd.is_empty(), egui::Button::new("->")).on_hover_text("Forward").clicked() {
                if let Some(next) = self.history_fwd.pop() {
                    self.history_back.push(self.path.clone());
                    action = Some(RemoteAction::Navigate(next));
                }
            }
            if ui.button("Up").clicked() {
                let up = parent_remote(&self.path);
                if up != self.path {
                    self.history_back.push(self.path.clone());
                    self.history_fwd.clear();
                    action = Some(RemoteAction::Navigate(up));
                }
            }
            if ui.add_enabled(has_device, egui::Button::new("Refresh")).clicked() {
                action = Some(RemoteAction::Refresh);
            }
            let te = ui.add_sized(
                [ui.available_width() - 2.0, 26.0],
                TextEdit::singleline(&mut self.path_input)
                    .font(egui::TextStyle::Monospace)
                    .margin(Margin::symmetric(8, 5)),
            );
            if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let target = crate::adb::normalize_remote(self.path_input.trim());
                self.history_back.push(self.path.clone());
                self.history_fwd.clear();
                action = Some(RemoteAction::Navigate(target));
            }
        });

        // Toolbar + filter
        ui.horizontal(|ui| {
            let push_btn = egui::Button::new(RichText::new("Push Files...").color(if has_device { pal.accent } else { pal.text_muted }))
                .fill(if has_device { pal.accent_soft } else { pal.bg_elevated });
            if ui.add_enabled(has_device, push_btn).clicked() {
                action = Some(RemoteAction::PushPicker);
            }
            let can_pull = has_device && !self.selected.is_empty();
            let pull_btn = egui::Button::new(RichText::new("<- Pull").color(if can_pull { pal.success } else { pal.text_muted }));
            if ui.add_enabled(can_pull, pull_btn).clicked() {
                let paths = self.selected.iter().cloned().collect();
                action = Some(RemoteAction::PullSelected(paths));
            }
            if ui.add_enabled(has_device, egui::Button::new("+ Folder")).clicked() {
                action = Some(RemoteAction::NewFolder);
            }
            if ui.add_enabled(has_device, egui::Button::new("+ File")).clicked() {
                action = Some(RemoteAction::NewFile);
            }
            if ui.add_enabled(has_device && !self.selected.is_empty(), egui::Button::new("Delete")).clicked() {
                let paths = self.selected.iter().cloned().collect();
                action = Some(RemoteAction::Delete(paths));
            }
            if ui.add_enabled(has_device, egui::Button::new("Search")).on_hover_text("Global remote search").clicked() {
                action = Some(RemoteAction::GlobalSearch);
            }
            if ui.add_enabled(has_device, egui::Button::new("Sync")).on_hover_text("Sync / Diff folders").clicked() {
                action = Some(RemoteAction::SyncFolder);
            }
            ui.add_sized(
                [ui.available_width().max(100.0), 26.0],
                TextEdit::singleline(&mut self.filter)
                    .hint_text("Filter files...")
                    .margin(Margin::symmetric(8, 5)),
            );
        });

        if let Some(err) = &self.error {
            ui.label(RichText::new(err).color(pal.danger));
        }
        if self.loading {
            ui.label(RichText::new("Listing remote directory...").color(pal.text_muted));
        }
        if !has_device {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("Connect an Android device with USB debugging enabled.").color(pal.text_muted));
            });
            return action;
        }
        ui.add_space(4.0);

        let fl = self.filter.to_lowercase();
        let visible: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                (show_hidden || !e.name.starts_with('.'))
                    && (fl.is_empty() || e.name.to_lowercase().contains(&fl))
            })
            .map(|(i, _)| i)
            .collect();

        let ctrl_down = ui.input(|i| i.modifiers.ctrl);
        let shift_down = ui.input(|i| i.modifiers.shift);

        // Ctrl+A select all when pane is hovered
        if ui.rect_contains_pointer(ui.available_rect_before_wrap())
            && ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::A))
        {
            for &i in &visible {
                self.selected.insert(self.entries[i].path.clone());
            }
        }
        let remote_text_color = pal.text_primary;
        let muted_color = pal.text_muted;
        let secondary_color = pal.text_secondary;
        let dark = pal.dark;

        let tbl_id = format!("{}_v4", self.table_id);
        let avail_w = ui.available_width().max(320.0);
        let name_init = (avail_w - 426.0).max(110.0);
        let name_max = (avail_w - 250.0).max(150.0);

        ui.push_id(&tbl_id, |ui| {
        TableBuilder::new(ui)
            .id_salt(&tbl_id)
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            .column(Column::initial(name_init).range(90.0..=name_max).clip(true))
            .column(Column::initial(78.0).range(52.0..=150.0).clip(true))
            .column(Column::initial(132.0).range(86.0..=190.0).clip(true))
            .column(Column::initial(92.0).range(64.0..=140.0).clip(true))
            .column(Column::remainder().at_least(92.0).clip(true))
            .header(28.0, |mut h| {
                h.col(|ui| {
                    ui.horizontal_centered(|ui| {
                        if ui.selectable_label(false, RichText::new(sort_hdr("Name", SortCol::Name, self.sort_col, self.sort_asc)).color(secondary_color).font(egui::FontId::new(12.5, crate::ui::theme::semibold_family()))).clicked() {
                            toggle_sort(&mut self.sort_col, &mut self.sort_asc, SortCol::Name);
                            self.sort_entries();
                        }
                    });
                });
                h.col(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.selectable_label(false, RichText::new(sort_hdr("Size", SortCol::Size, self.sort_col, self.sort_asc)).color(secondary_color).font(egui::FontId::new(12.5, crate::ui::theme::semibold_family()))).clicked() {
                            toggle_sort(&mut self.sort_col, &mut self.sort_asc, SortCol::Size);
                            self.sort_entries();
                        }
                    });
                });
                h.col(|ui| {
                    ui.horizontal_centered(|ui| {
                        if ui.selectable_label(false, RichText::new(sort_hdr("Modified", SortCol::Modified, self.sort_col, self.sort_asc)).color(secondary_color).font(egui::FontId::new(12.5, crate::ui::theme::semibold_family()))).clicked() {
                            toggle_sort(&mut self.sort_col, &mut self.sort_asc, SortCol::Modified);
                            self.sort_entries();
                        }
                    });
                });
                h.col(|ui| {
                    ui.horizontal_centered(|ui| {
                        let _ = ui.selectable_label(false, RichText::new("Perms").color(secondary_color).font(egui::FontId::new(12.5, crate::ui::theme::semibold_family())));
                    });
                });
                h.col(|ui| {
                    ui.horizontal_centered(|ui| {
                        let _ = ui.selectable_label(false, RichText::new("Owner").color(secondary_color).font(egui::FontId::new(12.5, crate::ui::theme::semibold_family())));
                    });
                });
            })
            .body(|body| {
                body.rows(28.0, visible.len(), |mut row| {
                    let vis_idx = row.index();
                    let ent = self.entries[visible[vis_idx]].clone();
                    let is_sel = self.selected.contains(&ent.path);
                    row.set_selected(is_sel);

                    let (tag, badge_fg, badge_bg) = file_badge(&ent.name, ent.is_dir, ent.is_symlink, dark);
                    let color = if ent.is_dir || ent.is_symlink { badge_fg } else { remote_text_color };

                    let mut clicked = false;
                    let mut dbl_clicked = false;
                    let mut ctx_action = None;

                    let (_, resp) = row.col(|ui| {
                        ui.horizontal_centered(|ui| {
                            draw_pill_badge(ui, tag, badge_fg, badge_bg);
                            let lbl = ui
                                .add(
                                    egui::Label::new(RichText::new(&ent.name).color(color))
                                        .selectable(false)
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if lbl.clicked() {
                                clicked = true;
                            }
                            if lbl.double_clicked() {
                                dbl_clicked = true;
                            }
                            lbl.context_menu(|ui| {
                                ctx_action = remote_context_menu(ui, &ent, &self.selected, root_mode);
                            });
                        });
                    });
                    let _ = resp;

                    row.col(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let txt = if ent.is_dir {
                                "—".to_string()
                            } else {
                                format_bytes(ent.size)
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(txt).monospace().color(if ent.is_dir { muted_color } else { secondary_color }),
                                )
                                .selectable(false),
                            )
                            .on_hover_cursor(egui::CursorIcon::Default)
                            .on_hover_text(format!("{} bytes", ent.size));
                        });
                    });
                    row.col(|ui| {
                        ui.horizontal_centered(|ui| {
                            ui.add(
                                egui::Label::new(RichText::new(format_mtime(ent.mtime)).monospace().color(muted_color))
                                    .selectable(false),
                            )
                            .on_hover_cursor(egui::CursorIcon::Default);
                        });
                    });
                    row.col(|ui| {
                        ui.horizontal_centered(|ui| {
                            ui.add(
                                egui::Label::new(RichText::new(format_mode(ent.mode)).monospace().color(muted_color))
                                    .selectable(false),
                            )
                            .on_hover_cursor(egui::CursorIcon::Default)
                            .on_hover_text(format!("{:04o}", ent.mode & 0o7777));
                        });
                    });
                    row.col(|ui| {
                        ui.horizontal_centered(|ui| {
                            let owner = match (&ent.owner_name, &ent.group_name) {
                                (Some(u), Some(g)) => format!("{u}:{g}"),
                                _ => format!("{}:{}", ent.uid, ent.gid),
                            };
                            ui.add(egui::Label::new(RichText::new(owner).color(muted_color)).selectable(false))
                                .on_hover_cursor(egui::CursorIcon::Default);
                        });
                    });

                    if row.response().clicked() {
                        clicked = true;
                    }
                    if row.response().double_clicked() {
                        dbl_clicked = true;
                    }

                    if clicked {
                        if shift_down {
                            if let Some(last) = self.last_clicked {
                                let lo = last.min(vis_idx);
                                let hi = last.max(vis_idx);
                                for vi in lo..=hi {
                                    self.selected.insert(self.entries[visible[vi]].path.clone());
                                }
                            } else {
                                self.selected.insert(ent.path.clone());
                            }
                        } else if ctrl_down {
                            if !self.selected.remove(&ent.path) {
                                self.selected.insert(ent.path.clone());
                            }
                        } else {
                            self.selected.clear();
                            self.selected.insert(ent.path.clone());
                        }
                        self.last_clicked = Some(vis_idx);
                    }

                    if dbl_clicked {
                        if ent.is_dir || ent.is_symlink {
                            self.history_back.push(self.path.clone());
                            self.history_fwd.clear();
                            action = Some(RemoteAction::Navigate(ent.path.clone()));
                        } else if ent.size <= 2 * 1024 * 1024 {
                            action = Some(RemoteAction::Edit(ent));
                        } else {
                            action = Some(RemoteAction::Properties(ent));
                        }
                    }

                    if let Some(a) = ctx_action {
                        action = Some(a);
                    }
                });
            });
        });

        action
    }
}

fn remote_context_menu(
    ui: &mut egui::Ui,
    ent: &RemoteEntry,
    selected: &HashSet<String>,
    root_mode: bool,
) -> Option<RemoteAction> {
    let mut act = None;
    let targets: Vec<String> = if selected.contains(&ent.path) && selected.len() > 1 {
        selected.iter().cloned().collect()
    } else {
        vec![ent.path.clone()]
    };

    if ui.button("Pull to PC").clicked() {
        act = Some(RemoteAction::PullSelected(targets.clone()));
        ui.close_menu();
    }
    if !ent.is_dir && ent.size <= 2 * 1024 * 1024 && ui.button("View / Edit Text").clicked() {
        act = Some(RemoteAction::Edit(ent.clone()));
        ui.close_menu();
    }
    if ui.button("Quick Preview").clicked() {
        act = Some(RemoteAction::Preview(ent.clone()));
        ui.close_menu();
    }
    if targets.len() > 1 && ui.button(format!("Batch Rename {} items...", targets.len())).clicked() {
        act = Some(RemoteAction::BatchRename(targets.clone()));
        ui.close_menu();
    }
    if ui.button("Rename").clicked() {
        act = Some(RemoteAction::Rename(ent.path.clone(), ent.name.clone()));
        ui.close_menu();
    }
    if root_mode && ui.button("Permissions / Owner (chmod/chown)").clicked() {
        act = Some(RemoteAction::Chmod(ent.clone()));
        ui.close_menu();
    }
    if ui.button("Copy on device...").clicked() {
        act = Some(RemoteAction::CopyOrMoveOnDevice { src: ent.path.clone(), is_move: false });
        ui.close_menu();
    }
    if ui.button("Move on device...").clicked() {
        act = Some(RemoteAction::CopyOrMoveOnDevice { src: ent.path.clone(), is_move: true });
        ui.close_menu();
    }
    if ui.button("Copy Path").clicked() {
        act = Some(RemoteAction::CopyPath(ent.path.clone()));
        ui.close_menu();
    }
    if ui.button("Properties / SHA-256").clicked() {
        act = Some(RemoteAction::Properties(ent.clone()));
        ui.close_menu();
    }
    ui.separator();
    if ui
        .button(RichText::new("Delete").color(Color32::from_rgb(248, 113, 113)))
        .clicked()
    {
        act = Some(RemoteAction::Delete(targets));
        ui.close_menu();
    }
    act
}
