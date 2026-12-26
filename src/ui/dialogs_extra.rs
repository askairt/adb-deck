use crate::adb::{file_name_remote, format_bytes, parent_remote};
use crate::ops::{compute_batch_rename, BatchRenameOptions, DiffAction, DiffItem};
use egui::{Color32, RichText, ScrollArea, TextEdit};
use std::collections::HashSet;

pub struct BatchRenameDialog {
    pub open: bool,
    pub is_remote: bool,
    #[allow(dead_code)]
    pub base_dir: String,
    pub items: Vec<(String, String)>, // (full path, name)
    pub opts: BatchRenameOptions,
}

impl BatchRenameDialog {
    pub fn new(is_remote: bool, base_dir: String, items: Vec<(String, String)>) -> Self {
        Self {
            open: true,
            is_remote,
            base_dir,
            items,
            opts: BatchRenameOptions::default(),
        }
    }
}

/// Returns `Some(true)` when Apply clicked.
pub fn render_batch_rename_dialog(ctx: &egui::Context, dlg: &mut BatchRenameDialog) -> Option<bool> {
    if !dlg.open {
        return None;
    }
    let mut result = None;
    let mut open = dlg.open;
    let names: Vec<String> = dlg.items.iter().map(|(_, n)| n.clone()).collect();
    let preview = compute_batch_rename(&names, &dlg.opts);
    egui::Window::new(if dlg.is_remote { "Batch Rename (Android)" } else { "Batch Rename (PC)" })
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(520.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Prefix:");
                ui.add(TextEdit::singleline(&mut dlg.opts.prefix).desired_width(90.0));
                ui.label("Suffix:");
                ui.add(TextEdit::singleline(&mut dlg.opts.suffix).desired_width(90.0));
            });
            ui.horizontal(|ui| {
                ui.label("Find:");
                ui.add(TextEdit::singleline(&mut dlg.opts.find).desired_width(90.0));
                ui.label("Replace:");
                ui.add(TextEdit::singleline(&mut dlg.opts.replace).desired_width(90.0));
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut dlg.opts.numbering, "Numbering");
                ui.label("Start:");
                ui.add(egui::DragValue::new(&mut dlg.opts.start).range(0..=99999));
                ui.label("Pad:");
                ui.add(egui::DragValue::new(&mut dlg.opts.pad).range(1..=8));
            });
            ui.separator();
            let collisions = preview.iter().filter(|p| p.collision).count();
            if collisions > 0 {
                ui.label(
                    RichText::new(format!("{collisions} name collision(s) detected - resolve before applying."))
                        .color(Color32::from_rgb(248, 113, 113)),
                );
            }
            ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for p in &preview {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(RichText::new(&p.old_name).monospace().small())
                                .selectable(false)
                                .truncate(),
                        );
                        ui.label(RichText::new("->").small().weak());
                        let col = if p.collision {
                            Color32::from_rgb(248, 113, 113)
                        } else if p.old_name == p.new_name {
                            ui.visuals().weak_text_color()
                        } else {
                            Color32::from_rgb(74, 222, 128)
                        };
                        ui.add(
                            egui::Label::new(RichText::new(&p.new_name).monospace().small().color(col))
                                .selectable(false)
                                .truncate(),
                        );
                    });
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(collisions == 0, egui::Button::new("Apply Rename"))
                    .clicked()
                {
                    result = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    result = Some(false);
                }
            });
        });
    dlg.open = open && result.is_none();
    result
}

pub struct SyncDiffDialog {
    pub open: bool,
    pub local_dir: String,
    pub remote_dir: String,
    pub items: Vec<DiffItem>,
    pub checked: HashSet<usize>,
}

impl SyncDiffDialog {
    pub fn new(local_dir: String, remote_dir: String, items: Vec<DiffItem>) -> Self {
        let mut checked = HashSet::new();
        for (i, it) in items.iter().enumerate() {
            if it.action != DiffAction::Same {
                checked.insert(i);
            }
        }
        Self {
            open: true,
            local_dir,
            remote_dir,
            items,
            checked,
        }
    }
}

pub enum SyncDialogAction {
    EnqueuePush(Vec<String>),
    EnqueuePull(Vec<String>),
}

pub fn render_sync_diff_dialog(
    ctx: &egui::Context,
    dlg: &mut SyncDiffDialog,
) -> Option<SyncDialogAction> {
    if !dlg.open {
        return None;
    }
    let mut action = None;
    let mut open = dlg.open;
    egui::Window::new("Sync / Diff Folders")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(640.0)
        .show(ctx, |ui| {
            ui.label(RichText::new(format!("Local:  {}", dlg.local_dir)).small().monospace());
            ui.label(RichText::new(format!("Remote: {}", dlg.remote_dir)).small().monospace());
            ui.separator();
            let pushes = dlg.items.iter().filter(|i| i.action.is_push()).count();
            let pulls = dlg.items.iter().filter(|i| i.action.is_pull()).count();
            let same = dlg.items.iter().filter(|i| i.action == DiffAction::Same).count();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("Push: {pushes}")).small().color(Color32::from_rgb(56, 189, 248)));
                ui.label(RichText::new(format!("Pull: {pulls}")).small().color(Color32::from_rgb(134, 239, 172)));
                ui.label(RichText::new(format!("Same: {same}")).small().weak());
            });
            ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for (i, it) in dlg.items.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let mut on = dlg.checked.contains(&i);
                        if ui.add_enabled(it.action != DiffAction::Same, egui::Checkbox::new(&mut on, "")).changed() {
                            if on {
                                dlg.checked.insert(i);
                            } else {
                                dlg.checked.remove(&i);
                            }
                        }
                        let col = match it.action {
                            DiffAction::PushNew | DiffAction::PushNewer => Color32::from_rgb(56, 189, 248),
                            DiffAction::PullNew | DiffAction::PullNewer => Color32::from_rgb(134, 239, 172),
                            DiffAction::Same => ui.visuals().weak_text_color(),
                        };
                        ui.label(RichText::new(it.action.label()).small().strong().color(col));
                        ui.label(RichText::new(&it.name).small().monospace());
                        let sz = match (it.local_size, it.remote_size) {
                            (Some(l), Some(r)) => format!("L {} / R {}", format_bytes(l), format_bytes(r)),
                            (Some(l), None) => format!("L {}", format_bytes(l)),
                            (None, Some(r)) => format!("R {}", format_bytes(r)),
                            _ => String::new(),
                        };
                        ui.label(RichText::new(sz).small().weak());
                    });
                }
            });
            ui.add_space(6.0);
            let push_paths: Vec<String> = dlg
                .items
                .iter()
                .enumerate()
                .filter(|(i, it)| dlg.checked.contains(i) && it.action.is_push())
                .map(|(_, it)| it.local_path.clone())
                .collect();
            let pull_paths: Vec<String> = dlg
                .items
                .iter()
                .enumerate()
                .filter(|(i, it)| dlg.checked.contains(i) && it.action.is_pull())
                .map(|(_, it)| it.remote_path.clone())
                .collect();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!push_paths.is_empty(), egui::Button::new(format!("Push Selected ({})", push_paths.len())))
                    .clicked()
                {
                    action = Some(SyncDialogAction::EnqueuePush(push_paths.clone()));
                }
                if ui
                    .add_enabled(!pull_paths.is_empty(), egui::Button::new(format!("Pull Selected ({})", pull_paths.len())))
                    .clicked()
                {
                    action = Some(SyncDialogAction::EnqueuePull(pull_paths.clone()));
                }
                if ui.button("Close").clicked() {
                    dlg.open = false;
                }
            });
        });
    dlg.open = open;
    if action.is_some() {
        dlg.open = false;
    }
    action
}

pub struct SearchDialog {
    pub open: bool,
    pub base_dir: String,
    pub query: String,
    pub searching: bool,
    pub results: Vec<String>,
    pub error: Option<String>,
}

impl SearchDialog {
    pub fn new(base_dir: String) -> Self {
        Self {
            open: true,
            base_dir,
            query: String::new(),
            searching: false,
            results: Vec::new(),
            error: None,
        }
    }
}

pub enum SearchDialogAction {
    Run(String, String),
    OpenParent(String),
}

pub fn render_search_dialog(
    ctx: &egui::Context,
    dlg: &mut SearchDialog,
) -> Option<SearchDialogAction> {
    if !dlg.open {
        return None;
    }
    let mut action = None;
    let mut open = dlg.open;
    egui::Window::new("Global Remote Search")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(520.0)
        .show(ctx, |ui| {
            ui.label(RichText::new(format!("Search under {}", dlg.base_dir)).small().monospace());
            ui.horizontal(|ui| {
                let te = ui.add(
                    TextEdit::singleline(&mut dlg.query)
                        .desired_width(280.0)
                        .hint_text("file name contains..."),
                );
                let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.add_enabled(!dlg.searching, egui::Button::new("Search")).clicked() || enter)
                    && !dlg.query.trim().is_empty()
                {
                    dlg.searching = true;
                    dlg.results.clear();
                    dlg.error = None;
                    action = Some(SearchDialogAction::Run(dlg.base_dir.clone(), dlg.query.trim().to_string()));
                }
            });
            if dlg.searching {
                ui.label(RichText::new("Searching...").weak());
            }
            if let Some(err) = &dlg.error {
                ui.label(RichText::new(err).color(Color32::from_rgb(248, 113, 113)));
            }
            ui.label(RichText::new(format!("{} result(s)", dlg.results.len())).small().weak());
            ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                for r in &dlg.results {
                    let name = file_name_remote(r);
                    let parent = parent_remote(r);
                    if ui
                        .selectable_label(false, RichText::new(format!("{name}    {parent}")).small().monospace())
                        .on_hover_text(r)
                        .clicked()
                    {
                        action = Some(SearchDialogAction::OpenParent(parent));
                    }
                }
            });
        });
    dlg.open = open;
    action
}
