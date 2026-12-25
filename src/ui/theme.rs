use crate::config::ThemeMode;
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, TextStyle, Visuals};
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg_canvas: Color32,
    pub bg_panel: Color32,
    pub bg_card: Color32,
    pub bg_elevated: Color32,
    pub bg_hover: Color32,
    pub bg_selected: Color32,
    pub bg_stripe: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub terminal_bg: Color32,
}

impl Palette {
    pub fn for_mode(dark: bool) -> Self {
        if dark {
            // Spacedrive / ForkLift inspired layered cool slate
            Self {
                dark: true,
                bg_canvas: Color32::from_rgb(13, 16, 23),     // Layer 0
                bg_panel: Color32::from_rgb(18, 22, 31),      // Layer 1
                bg_card: Color32::from_rgb(22, 27, 38),       // Layer 1.5
                bg_elevated: Color32::from_rgb(28, 35, 49),   // Layer 2
                bg_hover: Color32::from_rgb(34, 42, 58),
                bg_selected: Color32::from_rgb(22, 52, 79),
                bg_stripe: Color32::from_rgb(25, 31, 43),
                border: Color32::from_rgb(39, 48, 66),
                border_strong: Color32::from_rgb(56, 68, 92),
                text_primary: Color32::from_rgb(232, 238, 247),
                text_secondary: Color32::from_rgb(180, 193, 212),
                text_muted: Color32::from_rgb(122, 138, 163),
                accent: Color32::from_rgb(56, 189, 248),      // Sky 400
                accent_soft: Color32::from_rgb(18, 49, 71),
                success: Color32::from_rgb(52, 211, 153),     // Emerald 400
                warning: Color32::from_rgb(251, 191, 36),     // Amber 400
                warning_soft: Color32::from_rgb(58, 42, 14),
                danger: Color32::from_rgb(248, 113, 113),     // Red 400
                terminal_bg: Color32::from_rgb(11, 14, 20),
            }
        } else {
            // Windows 11 Files App inspired crisp light neutral
            Self {
                dark: false,
                bg_canvas: Color32::from_rgb(241, 245, 249),
                bg_panel: Color32::from_rgb(255, 255, 255),
                bg_card: Color32::from_rgb(255, 255, 255),
                bg_elevated: Color32::from_rgb(248, 250, 252),
                bg_hover: Color32::from_rgb(236, 242, 248),
                bg_selected: Color32::from_rgb(219, 234, 254),
                bg_stripe: Color32::from_rgb(248, 250, 252),
                border: Color32::from_rgb(220, 228, 238),
                border_strong: Color32::from_rgb(190, 203, 220),
                text_primary: Color32::from_rgb(15, 23, 42),
                text_secondary: Color32::from_rgb(51, 65, 85),
                text_muted: Color32::from_rgb(100, 116, 139),
                accent: Color32::from_rgb(2, 132, 199),       // Sky 600
                accent_soft: Color32::from_rgb(224, 242, 254),
                success: Color32::from_rgb(5, 150, 105),      // Emerald 600
                warning: Color32::from_rgb(217, 119, 6),      // Amber 600
                warning_soft: Color32::from_rgb(254, 243, 199),
                danger: Color32::from_rgb(220, 38, 38),       // Red 600
                terminal_bg: Color32::from_rgb(248, 250, 252),
            }
        }
    }
}

pub fn semibold_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Register bundled Inter (Regular + SemiBold) and JetBrains Mono fonts cleanly.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "inter_regular".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "inter_semibold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/Inter-SemiBold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "jetbrains_mono".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/JetBrainsMono-Regular.ttf"
        ))),
    );

    // Proportional UI text: Inter Regular primary, egui defaults as symbol fallback.
    if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
        fam.insert(0, "inter_regular".into());
    }
    // Monospace metadata / terminal: JetBrains Mono primary.
    if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
        fam.insert(0, "jetbrains_mono".into());
    }
    // SemiBold family for headings, active labels, pane titles.
    let mut sb_list = vec!["inter_semibold".to_string(), "inter_regular".to_string()];
    if let Some(defaults) = fonts.families.get(&FontFamily::Proportional) {
        for name in defaults {
            if name != "inter_regular" {
                sb_list.push(name.clone());
            }
        }
    }
    fonts.families.insert(semibold_family(), sb_list);

    ctx.set_fonts(fonts);
}

fn build_visuals(pal: Palette) -> Visuals {
    let mut v = if pal.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    v.panel_fill = pal.bg_panel;
    v.window_fill = pal.bg_card;
    v.faint_bg_color = pal.bg_stripe;
    v.extreme_bg_color = pal.bg_canvas;
    v.code_bg_color = pal.bg_elevated;
    v.override_text_color = Some(pal.text_primary);
    v.hyperlink_color = pal.accent;
    v.warn_fg_color = pal.warning;
    v.error_fg_color = pal.danger;

    v.selection.bg_fill = pal.bg_selected;
    v.selection.stroke = Stroke::new(1.0_f32, pal.accent);

    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_stroke = Stroke::new(1.0_f32, pal.border_strong);
    v.window_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if pal.dark { 110 } else { 32 }),
    };

    // Widget states: calm rounded controls with clear hover feedback
    let r = CornerRadius::same(6);

    v.widgets.noninteractive.bg_fill = pal.bg_panel;
    v.widgets.noninteractive.weak_bg_fill = pal.bg_card;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    v.widgets.noninteractive.corner_radius = r;

    v.widgets.inactive.bg_fill = pal.bg_elevated;
    v.widgets.inactive.weak_bg_fill = pal.bg_elevated;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text_secondary);
    v.widgets.inactive.corner_radius = r;

    v.widgets.hovered.bg_fill = pal.bg_hover;
    v.widgets.hovered.weak_bg_fill = pal.bg_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.border_strong);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    v.widgets.hovered.corner_radius = r;
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = pal.accent_soft;
    v.widgets.active.weak_bg_fill = pal.accent_soft;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, pal.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    v.widgets.active.corner_radius = r;

    v.widgets.open.bg_fill = pal.bg_hover;
    v.widgets.open.weak_bg_fill = pal.bg_hover;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, pal.accent);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    v.widgets.open.corner_radius = r;

    v.striped = true;
    v
}

pub fn apply_theme_and_style(ctx: &egui::Context, mode: &ThemeMode, ui_scale: f32) {
    let scale = ui_scale.clamp(0.85, 1.40);
    ctx.set_visuals_of(egui::Theme::Dark, build_visuals(Palette::for_mode(true)));
    ctx.set_visuals_of(egui::Theme::Light, build_visuals(Palette::for_mode(false)));

    let apply_style = |style: &mut egui::Style| {
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(17.5 * scale, semibold_family()),
        );
        style.text_styles.insert(
            TextStyle::Name("Semibold".into()),
            FontId::new(13.5 * scale, semibold_family()),
        );
        style.text_styles.insert(
            TextStyle::Body,
            FontId::new(13.5 * scale, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(13.0 * scale, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(12.2 * scale, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(12.5 * scale, FontFamily::Monospace),
        );

        style.spacing.item_spacing = egui::vec2(8.0, 5.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.window_margin = Margin::same(12);
        style.spacing.interact_size = egui::vec2(40.0, 26.0 * scale.max(1.0));
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.bar_inner_margin = 2.0;
        style.spacing.scroll.floating = false;
    };

    ctx.style_mut_of(egui::Theme::Dark, apply_style);
    ctx.style_mut_of(egui::Theme::Light, apply_style);

    match mode {
        ThemeMode::Dark => ctx.set_theme(egui::ThemePreference::Dark),
        ThemeMode::Light => ctx.set_theme(egui::ThemePreference::Light),
    }
}

/// Crisp semantic badge (`tag`, `fg_color`, `bg_color`) for file rows (no missing glyph risk).
pub fn file_badge(name: &str, is_dir: bool, is_symlink: bool, dark: bool) -> (&'static str, Color32, Color32) {
    if is_dir {
        return if dark {
            ("DIR", Color32::from_rgb(125, 211, 252), Color32::from_rgb(20, 48, 72))
        } else {
            ("DIR", Color32::from_rgb(3, 105, 161), Color32::from_rgb(224, 242, 254))
        };
    }
    if is_symlink {
        return if dark {
            ("LNK", Color32::from_rgb(216, 180, 254), Color32::from_rgb(49, 31, 74))
        } else {
            ("LNK", Color32::from_rgb(107, 33, 168), Color32::from_rgb(243, 232, 255))
        };
    }
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "apk" | "xapk" | "apkm" | "aab" => {
            if dark {
                ("APK", Color32::from_rgb(110, 231, 183), Color32::from_rgb(16, 52, 42))
            } else {
                ("APK", Color32::from_rgb(4, 120, 87), Color32::from_rgb(209, 250, 229))
            }
        }
        "zip" | "tar" | "gz" | "7z" | "rar" | "xz" | "zst" => {
            if dark {
                ("ZIP", Color32::from_rgb(252, 211, 77), Color32::from_rgb(60, 45, 16))
            } else {
                ("ZIP", Color32::from_rgb(180, 83, 9), Color32::from_rgb(254, 243, 199))
            }
        }
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "heic" => {
            if dark {
                ("IMG", Color32::from_rgb(249, 168, 212), Color32::from_rgb(62, 28, 48))
            } else {
                ("IMG", Color32::from_rgb(190, 24, 93), Color32::from_rgb(252, 231, 243))
            }
        }
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "mp3" | "wav" | "flac" | "ogg" | "m4a" => {
            if dark {
                ("MED", Color32::from_rgb(196, 181, 253), Color32::from_rgb(42, 34, 72))
            } else {
                ("MED", Color32::from_rgb(109, 40, 217), Color32::from_rgb(237, 233, 254))
            }
        }
        "img" | "bin" | "iso" | "so" | "elf" | "exe" | "dll" => {
            if dark {
                ("BIN", Color32::from_rgb(253, 186, 116), Color32::from_rgb(60, 36, 18))
            } else {
                ("BIN", Color32::from_rgb(194, 65, 12), Color32::from_rgb(255, 237, 213))
            }
        }
        "txt" | "md" | "log" | "json" | "xml" | "prop" | "conf" | "ini" | "yaml" | "yml" | "toml" | "sh" | "py" | "rs" | "js" | "ts" => {
            if dark {
                ("TXT", Color32::from_rgb(165, 180, 252), Color32::from_rgb(30, 36, 68))
            } else {
                ("TXT", Color32::from_rgb(67, 56, 202), Color32::from_rgb(224, 231, 255))
            }
        }
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "csv" => {
            if dark {
                ("DOC", Color32::from_rgb(252, 165, 165), Color32::from_rgb(64, 26, 26))
            } else {
                ("DOC", Color32::from_rgb(185, 28, 28), Color32::from_rgb(254, 226, 226))
            }
        }
        _ => {
            if dark {
                ("FIL", Color32::from_rgb(148, 163, 184), Color32::from_rgb(31, 38, 52))
            } else {
                ("FIL", Color32::from_rgb(71, 85, 105), Color32::from_rgb(226, 232, 240))
            }
        }
    }
}

pub fn draw_pill_badge(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(5, 2))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(text)
                        .font(FontId::new(10.0, FontFamily::Monospace))
                        .color(fg),
                )
                .selectable(false),
            )
            .on_hover_cursor(egui::CursorIcon::Default);
        });
}
