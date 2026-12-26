use crate::adb::{format_bytes, format_duration};
use crate::audio::PostAction;
use crate::config::{AppConfig, ConflictPolicy};
use crate::transfer::{QueueSnapshot, TransferEngine, TransferStatus};
use egui::{Color32, Pos2, ProgressBar, Rect, RichText, Stroke, Vec2};
use egui_extras::{Column, TableBuilder};

pub fn transfers_ui(
    ui: &mut egui::Ui,
    engine: &TransferEngine,
    snap: &QueueSnapshot,
    default_policy: ConflictPolicy,
    io_buffer_kib: usize,
    use_v2_sync: bool,
    dark_mode: bool,
    config: &mut AppConfig,
    post_action: &mut PostAction,
) {
    // Summary bar + controls
    ui.horizontal_wrapped(|ui| {
        let ratio = if snap.total_bytes > 0 {
            (snap.transferred_bytes as f32 / snap.total_bytes as f32).clamp(0.0, 1.0)
        } else if snap.total_files > 0 {
            (snap.done_files as f32 / snap.total_files as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let speed_str = if snap.aggregate_speed_bps > 1.0 {
            format!("{}/s", format_bytes(snap.aggregate_speed_bps as u64))
        } else {
            "0 B/s".to_string()
        };
        let eta_str = snap
            .eta_secs
            .map(format_duration)
            .unwrap_or_else(|| "--".to_string());

        let state_label = if snap.paused {
            "PAUSED"
        } else if snap.scanning {
            "SCANNING"
        } else if snap.active_files > 0 {
            "STREAMING"
        } else {
            "IDLE"
        };
        let state_color = match state_label {
            "STREAMING" => Color32::from_rgb(56, 189, 248),
            "SCANNING" => Color32::from_rgb(251, 191, 36),
            "PAUSED" => Color32::from_rgb(245, 158, 11),
            _ => ui.visuals().weak_text_color(),
        };

        ui.label(RichText::new(state_label).color(state_color).strong().small());
        ui.separator();
        ui.label(
            RichText::new(format!(
                "{}/{} files | {} / {} | {} | ETA {}",
                snap.done_files,
                snap.total_files,
                format_bytes(snap.transferred_bytes),
                format_bytes(snap.total_bytes),
                speed_str,
                eta_str
            ))
            .small(),
        );
        if snap.failed_files > 0 {
            ui.label(
                RichText::new(format!("{} failed", snap.failed_files))
                    .color(Color32::from_rgb(248, 113, 113))
                    .strong()
                    .small(),
            );
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Clear Done").clicked() {
                engine.clear_completed();
            }
            if snap.failed_files > 0
                && ui.small_button("Retry Failed").clicked()
            {
                engine.retry_failed(default_policy, io_buffer_kib, use_v2_sync);
            }
            if (snap.active_files > 0 || snap.scanning) && ui.small_button("Cancel All").clicked() {
                engine.cancel_all();
            }
            if ui
                .small_button(if snap.paused { "Resume" } else { "Pause" })
                .clicked()
            {
                engine.toggle_pause();
            }
            ui.add(
                ProgressBar::new(ratio)
                    .desired_width(140.0)
                    .text(format!("{:.1}%", ratio * 100.0)),
            );
        });
    });

    // Quick toggles: auto-scroll, auto-verify, audio FX, bandwidth limit, post-completion action
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut config.auto_scroll_active_transfer, "Auto-scroll active")
            .on_hover_text("Automatically scroll the queue table to the currently streaming file");
        ui.separator();
        ui.checkbox(&mut config.auto_verify_sha256, "Auto-verify SHA-256")
            .on_hover_text("Compare local and remote SHA-256 after each transfer");
        ui.separator();
        ui.checkbox(&mut config.audio_fx_enabled, "Audio FX")
            .on_hover_text("Play sound effects when opening folders and when copy/move/delete finishes");
        ui.separator();
        ui.label(RichText::new("When done:").small());
        egui::ComboBox::from_id_salt("post_transfer_action")
            .selected_text(post_action.label())
            .width(105.0)
            .show_ui(ui, |ui| {
                for &opt in &PostAction::ALL {
                    ui.selectable_value(post_action, opt, opt.label());
                }
            })
            .response
            .on_hover_text("Action to run automatically once copy, move, or delete finishes");
        ui.separator();
        ui.label(RichText::new("Bandwidth limit:").small());
        ui.add(
            egui::DragValue::new(&mut config.bandwidth_limit_mibs)
                .range(0.0..=1000.0)
                .speed(0.1)
                .suffix(" MiB/s"),
        )
        .on_hover_text("0 = unlimited. Applies to new/retried transfers.");
        if config.bandwidth_limit_mibs > 0.0
            && ui.small_button("Off").clicked()
        {
            config.bandwidth_limit_mibs = 0.0;
        }
    });

    // Active stream hero cards + live throughput sparkline
    if snap.active_files > 0 || !snap.speed_history.is_empty() {
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            let spark_w = 180.0;
            let active_w = (ui.available_width() - spark_w - 14.0).max(200.0);
            ui.vertical(|ui| {
                ui.set_width(active_w);
                for it in snap
                    .items
                    .iter()
                    .filter(|i| matches!(i.status, TransferStatus::Streaming))
                    .take(3)
                {
                    let pct = if it.total_bytes > 0 {
                        (it.transferred_bytes as f32 / it.total_bytes as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let short_name = crate::adb::file_name_remote(&it.dest);
                    let arrow = if matches!(it.direction, crate::transfer::TransferDirection::Push) {
                        "PUSH ->"
                    } else {
                        "PULL <-"
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(arrow)
                                .small()
                                .strong()
                                .color(Color32::from_rgb(56, 189, 248)),
                        );
                        ui.label(RichText::new(short_name).small().strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} / {} ({}/s)",
                                    format_bytes(it.transferred_bytes),
                                    format_bytes(it.total_bytes),
                                    format_bytes(it.speed_bps as u64)
                                ))
                                .small()
                                .monospace(),
                            );
                        });
                    });
                    ui.add(
                        ProgressBar::new(pct)
                            .desired_height(10.0)
                            .show_percentage(),
                    );
                }
                if snap.active_files == 0 {
                    ui.label(RichText::new("No active streams.").weak().small());
                }
            });

            draw_sparkline(ui, Vec2::new(spark_w, 42.0), &snap.speed_history, dark_mode);
        });
    }

    ui.add_space(3.0);
    // Virtualized queue table
    let row_h = 26.0;
    let total_rows = snap.items.len();
    if total_rows == 0 {
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new("Transfer queue empty. Drag files from Explorer into the Android pane or click Push / Pull.")
                    .weak(),
            );
        });
        return;
    }

    let active_row = if config.auto_scroll_active_transfer {
        snap.items
            .iter()
            .position(|i| matches!(i.status, TransferStatus::Streaming))
    } else {
        None
    };

    let mut table = TableBuilder::new(ui)
        .id_salt("transfer_queue_table")
        .striped(true)
        .resizable(true)
        .column(Column::exact(60.0))
        .column(Column::initial(230.0).at_least(100.0))
        .column(Column::initial(250.0).at_least(100.0))
        .column(Column::exact(120.0))
        .column(Column::exact(165.0))
        .column(Column::remainder().at_least(120.0))
        .column(Column::exact(60.0));
    if let Some(row_idx) = active_row {
        table = table.scroll_to_row(row_idx, Some(egui::Align::Center));
    }

    table
        .header(26.0, |mut h| {
            for title in ["Dir", "Source", "Destination", "Progress", "Bytes", "Status", "Action"] {
                h.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(row_h, total_rows, |mut row| {
                let it = &snap.items[row.index()];
                let ratio = if it.total_bytes > 0 {
                    (it.transferred_bytes as f32 / it.total_bytes as f32).clamp(0.0, 1.0)
                } else if matches!(it.status, TransferStatus::Done) {
                    1.0
                } else {
                    0.0
                };
                row.col(|ui| {
                    let c = match it.direction {
                        crate::transfer::TransferDirection::Push => Color32::from_rgb(56, 189, 248),
                        crate::transfer::TransferDirection::Pull => Color32::from_rgb(134, 239, 172),
                    };
                    ui.label(RichText::new(it.direction.label()).small().strong().color(c));
                });
                row.col(|ui| {
                    ui.label(RichText::new(&it.source).small()).on_hover_text(&it.source);
                });
                row.col(|ui| {
                    ui.label(RichText::new(&it.dest).small()).on_hover_text(&it.dest);
                });
                row.col(|ui| {
                    ui.add(
                        ProgressBar::new(ratio)
                            .desired_height(13.0)
                            .text(format!("{:.0}%", ratio * 100.0)),
                    );
                });
                row.col(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} / {}",
                            format_bytes(it.transferred_bytes),
                            format_bytes(it.total_bytes)
                        ))
                        .small()
                        .monospace(),
                    );
                });
                row.col(|ui| {
                    let (txt, color) = match &it.status {
                        TransferStatus::Queued => ("Queued".into(), ui.visuals().weak_text_color()),
                        TransferStatus::Streaming => (
                            format!("{}/s", format_bytes(it.speed_bps as u64)),
                            Color32::from_rgb(56, 189, 248),
                        ),
                        TransferStatus::Done => ("Done".into(), Color32::from_rgb(74, 222, 128)),
                        TransferStatus::Skipped => ("Skipped".into(), Color32::from_rgb(251, 191, 36)),
                        TransferStatus::Cancelled => ("Cancelled".into(), ui.visuals().weak_text_color()),
                        TransferStatus::Failed(e) => (e.clone(), Color32::from_rgb(248, 113, 113)),
                    };
                    let lbl = ui.label(RichText::new(&txt).small().color(color));
                    if matches!(it.status, TransferStatus::Failed(_)) {
                        lbl.on_hover_text(txt);
                    }
                    if let Some(badge) = it.verify.badge() {
                        let (bc, btxt) = match &it.verify {
                            crate::transfer::VerifyState::Verified => (Color32::from_rgb(74, 222, 128), "VERIFIED"),
                            crate::transfer::VerifyState::Mismatch(m) => {
                                let _ = m;
                                (Color32::from_rgb(248, 113, 113), "MISMATCH")
                            }
                            _ => (ui.visuals().weak_text_color(), ""),
                        };
                        let resp = ui.label(RichText::new(badge).small().strong().color(bc));
                        if btxt == "MISMATCH" {
                            if let crate::transfer::VerifyState::Mismatch(m) = &it.verify {
                                resp.on_hover_text(m);
                            }
                        }
                    }
                    if let Some(off) = it.resumed_from {
                        ui.label(RichText::new(format!("resumed@{}", format_bytes(off))).small().weak());
                    }
                });
                row.col(|ui| {
                    if matches!(it.status, TransferStatus::Queued | TransferStatus::Streaming)
                        && ui.small_button("Stop").clicked()
                    {
                        engine.cancel_item(it.id);
                    }
                });
            });
        });
}

fn draw_sparkline(ui: &mut egui::Ui, size: Vec2, samples: &[f32], dark_mode: bool) {
    let (rect, _resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let bg = if dark_mode {
        Color32::from_rgb(17, 24, 39)
    } else {
        Color32::from_rgb(241, 245, 249)
    };
    let border = if dark_mode {
        Color32::from_rgb(51, 65, 85)
    } else {
        Color32::from_rgb(203, 213, 225)
    };
    painter.rect_filled(rect, 4.0, bg);
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);

    if samples.len() >= 2 {
        let max_v = samples
            .iter()
            .copied()
            .fold(1.0f32, f32::max)
            .max(1.0);
        let pad = 4.0;
        let inner = Rect::from_min_max(
            Pos2::new(rect.min.x + pad, rect.min.y + 12.0),
            Pos2::new(rect.max.x - pad, rect.max.y - pad),
        );
        let step_x = inner.width() / (samples.len() - 1) as f32;
        let pts: Vec<Pos2> = samples
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let x = inner.min.x + i as f32 * step_x;
                let y = inner.max.y - ((*v / max_v).clamp(0.0, 1.0) * inner.height());
                Pos2::new(x, y)
            })
            .collect();
        let fill_color = Color32::from_rgba_unmultiplied(56, 189, 248, if dark_mode { 28 } else { 36 });
        let mut mesh = egui::Mesh::default();
        for w in pts.windows(2) {
            let base = mesh.vertices.len() as u32;
            let p0 = w[0];
            let p1 = w[1];
            mesh.colored_vertex(p0, fill_color);
            mesh.colored_vertex(p1, fill_color);
            mesh.colored_vertex(Pos2::new(p1.x, inner.max.y), fill_color);
            mesh.colored_vertex(Pos2::new(p0.x, inner.max.y), fill_color);
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
        painter.add(egui::Shape::mesh(mesh));
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(1.8_f32, Color32::from_rgb(56, 189, 248)),
        ));
        let cur = samples.last().copied().unwrap_or(0.0);
        painter.text(
            Pos2::new(rect.min.x + 6.0, rect.min.y + 2.0),
            egui::Align2::LEFT_TOP,
            format!("{:.1} MiB/s (peak {:.1})", cur, max_v),
            egui::FontId::proportional(10.0),
            if dark_mode {
                Color32::from_rgb(203, 213, 225)
            } else {
                Color32::from_rgb(51, 65, 85)
            },
        );
    } else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Throughput graph",
            egui::FontId::proportional(10.0),
            ui.visuals().weak_text_color(),
        );
    }
}
