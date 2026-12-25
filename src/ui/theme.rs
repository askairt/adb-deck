use crate::config::{CrtMode, ThemeMode};
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Pos2, Rect, Stroke, TextStyle, Visuals};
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
    pub fn for_theme(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::for_mode(true),
            ThemeMode::Light => Self::for_mode(false),
            ThemeMode::PipBoyGreen => Self {
                dark: true,
                bg_canvas: Color32::from_rgb(5, 13, 7),
                bg_panel: Color32::from_rgb(7, 19, 10),
                bg_card: Color32::from_rgb(9, 24, 13),
                bg_elevated: Color32::from_rgb(13, 33, 18),
                bg_hover: Color32::from_rgb(18, 48, 25),
                bg_selected: Color32::from_rgb(20, 66, 33),
                bg_stripe: Color32::from_rgb(11, 28, 15),
                border: Color32::from_rgb(24, 72, 36),
                border_strong: Color32::from_rgb(38, 118, 58),
                text_primary: Color32::from_rgb(154, 255, 178),
                text_secondary: Color32::from_rgb(96, 224, 128),
                text_muted: Color32::from_rgb(58, 152, 82),
                accent: Color32::from_rgb(34, 255, 118),
                accent_soft: Color32::from_rgb(16, 58, 30),
                success: Color32::from_rgb(74, 255, 138),
                warning: Color32::from_rgb(255, 196, 61),
                warning_soft: Color32::from_rgb(52, 40, 12),
                danger: Color32::from_rgb(255, 102, 102),
                terminal_bg: Color32::from_rgb(4, 11, 6),
            },
            ThemeMode::PipBoyAmber => Self {
                dark: true,
                bg_canvas: Color32::from_rgb(14, 9, 4),
                bg_panel: Color32::from_rgb(20, 13, 5),
                bg_card: Color32::from_rgb(25, 16, 7),
                bg_elevated: Color32::from_rgb(34, 22, 9),
                bg_hover: Color32::from_rgb(48, 31, 12),
                bg_selected: Color32::from_rgb(66, 42, 14),
                bg_stripe: Color32::from_rgb(29, 19, 8),
                border: Color32::from_rgb(80, 52, 18),
                border_strong: Color32::from_rgb(128, 84, 26),
                text_primary: Color32::from_rgb(255, 206, 122),
                text_secondary: Color32::from_rgb(245, 170, 62),
                text_muted: Color32::from_rgb(172, 114, 38),
                accent: Color32::from_rgb(255, 180, 48),
                accent_soft: Color32::from_rgb(62, 40, 12),
                success: Color32::from_rgb(190, 235, 92),
                warning: Color32::from_rgb(255, 214, 82),
                warning_soft: Color32::from_rgb(64, 48, 12),
                danger: Color32::from_rgb(255, 104, 82),
                terminal_bg: Color32::from_rgb(11, 7, 3),
            },
            ThemeMode::PipBoyCyan => Self {
                dark: true,
                bg_canvas: Color32::from_rgb(4, 11, 16),
                bg_panel: Color32::from_rgb(6, 17, 24),
                bg_card: Color32::from_rgb(8, 22, 31),
                bg_elevated: Color32::from_rgb(12, 30, 42),
                bg_hover: Color32::from_rgb(17, 44, 62),
                bg_selected: Color32::from_rgb(18, 60, 86),
                bg_stripe: Color32::from_rgb(10, 26, 36),
                border: Color32::from_rgb(24, 68, 92),
                border_strong: Color32::from_rgb(42, 112, 148),
                text_primary: Color32::from_rgb(168, 238, 255),
                text_secondary: Color32::from_rgb(98, 208, 242),
                text_muted: Color32::from_rgb(60, 142, 172),
                accent: Color32::from_rgb(68, 226, 255),
                accent_soft: Color32::from_rgb(14, 52, 72),
                success: Color32::from_rgb(80, 245, 185),
                warning: Color32::from_rgb(255, 198, 72),
                warning_soft: Color32::from_rgb(56, 42, 14),
                danger: Color32::from_rgb(255, 108, 108),
                terminal_bg: Color32::from_rgb(3, 9, 14),
            },
            ThemeMode::PipBoyWhite => Self {
                dark: true,
                bg_canvas: Color32::from_rgb(10, 12, 11),
                bg_panel: Color32::from_rgb(15, 18, 16),
                bg_card: Color32::from_rgb(19, 23, 21),
                bg_elevated: Color32::from_rgb(27, 32, 29),
                bg_hover: Color32::from_rgb(38, 45, 41),
                bg_selected: Color32::from_rgb(52, 62, 56),
                bg_stripe: Color32::from_rgb(22, 27, 24),
                border: Color32::from_rgb(52, 62, 56),
                border_strong: Color32::from_rgb(92, 108, 98),
                text_primary: Color32::from_rgb(234, 244, 238),
                text_secondary: Color32::from_rgb(186, 204, 192),
                text_muted: Color32::from_rgb(122, 138, 128),
                accent: Color32::from_rgb(218, 245, 228),
                accent_soft: Color32::from_rgb(42, 54, 46),
                success: Color32::from_rgb(168, 240, 192),
                warning: Color32::from_rgb(250, 210, 122),
                warning_soft: Color32::from_rgb(52, 42, 18),
                danger: Color32::from_rgb(255, 124, 124),
                terminal_bg: Color32::from_rgb(8, 10, 9),
            },
        }
    }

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
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border_strong);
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
    let active_pal = Palette::for_theme(*mode);
    if mode.is_dark() {
        ctx.set_visuals_of(egui::Theme::Dark, build_visuals(active_pal));
        ctx.set_visuals_of(egui::Theme::Light, build_visuals(Palette::for_mode(false)));
    } else {
        ctx.set_visuals_of(egui::Theme::Dark, build_visuals(Palette::for_mode(true)));
        ctx.set_visuals_of(egui::Theme::Light, build_visuals(active_pal));
    }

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
        ThemeMode::Light => ctx.set_theme(egui::ThemePreference::Light),
        _ => ctx.set_theme(egui::ThemePreference::Dark),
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

#[derive(Debug, Clone, Copy)]
pub enum ToolbarIcon {
    Split,
    DualRemote,
    Preview,
    Screenshot,
    Crt,
    ThemeSun,
    ThemeMoon,
    Settings,
}

/// Compact square 28x28 vector icon button with crisp painter strokes (no missing Unicode glyphs).
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: ToolbarIcon,
    tooltip: &str,
    active: bool,
    pal: Palette,
    accent_override: Option<Color32>,
) -> egui::Response {
    let size = egui::vec2(28.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let accent = accent_override.unwrap_or(pal.accent);
    let bg = if active {
        if accent_override.is_some() {
            pal.warning_soft
        } else {
            pal.accent_soft
        }
    } else if resp.hovered() {
        pal.bg_hover
    } else {
        pal.bg_elevated
    };
    let border = if active {
        accent
    } else if resp.hovered() {
        pal.border_strong
    } else {
        pal.border
    };
    let fg = if active {
        accent
    } else if resp.hovered() {
        pal.text_primary
    } else {
        pal.text_secondary
    };

    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(6), bg);
    p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);

    let c = rect.center();
    let s = Stroke::new(1.5_f32, fg);
    match icon {
        ToolbarIcon::Split => {
            let r = Rect::from_center_size(c, egui::vec2(14.0, 12.0));
            p.rect_stroke(r, CornerRadius::same(2), s, egui::StrokeKind::Inside);
            p.line_segment([Pos2::new(c.x, r.top() + 1.0), Pos2::new(c.x, r.bottom() - 1.0)], s);
        }
        ToolbarIcon::DualRemote => {
            let r1 = Rect::from_center_size(Pos2::new(c.x - 4.0, c.y), egui::vec2(6.0, 12.0));
            let r2 = Rect::from_center_size(Pos2::new(c.x + 4.0, c.y), egui::vec2(6.0, 12.0));
            p.rect_stroke(r1, CornerRadius::same(1), s, egui::StrokeKind::Inside);
            p.rect_stroke(r2, CornerRadius::same(1), s, egui::StrokeKind::Inside);
        }
        ToolbarIcon::Preview => {
            let r = Rect::from_center_size(c, egui::vec2(14.0, 12.0));
            p.rect_stroke(r, CornerRadius::same(2), s, egui::StrokeKind::Inside);
            let side = Rect::from_min_max(Pos2::new(c.x + 2.0, r.top() + 1.0), Pos2::new(r.right() - 1.0, r.bottom() - 1.0));
            p.rect_filled(side, CornerRadius::same(0), fg.linear_multiply(0.45));
        }
        ToolbarIcon::Screenshot => {
            let r = Rect::from_center_size(Pos2::new(c.x, c.y + 1.0), egui::vec2(14.0, 10.0));
            p.rect_stroke(r, CornerRadius::same(2), s, egui::StrokeKind::Inside);
            p.circle_stroke(Pos2::new(c.x, c.y + 1.0), 2.8, s);
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x, r.top() - 1.5), egui::vec2(5.0, 2.5)), CornerRadius::same(1), fg);
        }
        ToolbarIcon::Crt => {
            let r = Rect::from_center_size(c, egui::vec2(14.0, 11.0));
            p.rect_stroke(r, CornerRadius::same(2), s, egui::StrokeKind::Inside);
            for dy in [-2.5_f32, 0.0, 2.5] {
                p.line_segment(
                    [Pos2::new(r.left() + 2.0, c.y + dy), Pos2::new(r.right() - 2.0, c.y + dy)],
                    Stroke::new(1.0_f32, fg),
                );
            }
        }
        ToolbarIcon::ThemeSun => {
            p.circle_stroke(c, 3.2, s);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let dir = egui::vec2(a.cos(), a.sin());
                p.line_segment([c + dir * 5.2, c + dir * 7.2], Stroke::new(1.4_f32, fg));
            }
        }
        ToolbarIcon::ThemeMoon => {
            p.circle_filled(c, 5.2, fg);
            p.circle_filled(c + egui::vec2(2.6, -2.0), 4.6, bg);
        }
        ToolbarIcon::Settings => {
            p.circle_stroke(c, 3.4, s);
            for i in 0..6 {
                let a = (i as f32) * (std::f32::consts::TAU / 6.0);
                let dir = egui::vec2(a.cos(), a.sin());
                p.line_segment([c + dir * 4.4, c + dir * 6.8], Stroke::new(2.0_f32, fg));
            }
        }
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

#[derive(Debug, Clone, Copy)]
pub enum MenuIcon {
    ViewEye,
    ToolsWrench,
}

/// Draw a crisp compact dropdown menu button with an SVG-style vector icon and vector chevron.
pub fn icon_menu_button<R>(
    ui: &mut egui::Ui,
    id_salt: &str,
    icon: MenuIcon,
    label: &str,
    pal: Palette,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) {
    let popup_id = ui.make_persistent_id(id_salt);
    let is_open = ui.memory(|m| m.is_popup_open(popup_id));

    let font = FontId::new(13.0, FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), pal.text_primary);
    let pad_x = 10.0_f32;
    let icon_w = 15.0_f32;
    let gap = 6.0_f32;
    let chev_w = 8.0_f32;
    let total_w = pad_x + icon_w + gap + galley.size().x + 6.0 + chev_w + pad_x;
    let size = egui::vec2(total_w, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());

    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }

    let bg = if is_open {
        pal.accent_soft
    } else if resp.hovered() {
        pal.bg_hover
    } else {
        pal.bg_elevated
    };
    let border = if is_open {
        pal.accent
    } else if resp.hovered() {
        pal.border_strong
    } else {
        pal.border
    };
    let fg = if is_open {
        pal.accent
    } else if resp.hovered() {
        pal.text_primary
    } else {
        pal.text_secondary
    };

    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(6), bg);
    p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);

    let ic = Pos2::new(rect.left() + pad_x + icon_w * 0.5, rect.center().y);
    let s = Stroke::new(1.4_f32, fg);
    match icon {
        MenuIcon::ViewEye => {
            // Smooth eye outline built from two sampled quadratic arcs + crisp pupil
            let steps = 10;
            let mut top_pts = Vec::with_capacity(steps + 1);
            let mut bot_pts = Vec::with_capacity(steps + 1);
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let x = ic.x - 6.8 + t * 13.6;
                let arch = 4.0 * t * (1.0 - t) * 5.0;
                top_pts.push(Pos2::new(x, ic.y - arch));
                bot_pts.push(Pos2::new(x, ic.y + arch));
            }
            p.add(egui::Shape::line(top_pts, s));
            p.add(egui::Shape::line(bot_pts, s));
            p.circle_filled(ic, 2.0, fg);
        }
        MenuIcon::ToolsWrench => {
            // Crisp diagonal wrench handle + open jaw ring
            let handle_start = Pos2::new(ic.x - 5.2, ic.y + 5.2);
            let handle_end = Pos2::new(ic.x + 1.8, ic.y - 1.8);
            p.line_segment([handle_start, handle_end], Stroke::new(2.1_f32, fg));
            let head_c = Pos2::new(ic.x + 3.2, ic.y - 3.2);
            p.circle_filled(head_c, 3.6, fg);
            // Cut out wrench jaw opening using button background color
            p.rect_filled(
                Rect::from_center_size(Pos2::new(head_c.x + 2.0, head_c.y - 2.0), egui::vec2(3.6, 3.6)),
                CornerRadius::same(1),
                bg,
            );
            p.circle_filled(Pos2::new(handle_start.x, handle_start.y), 1.1, fg);
        }
    }

    let text_pos = Pos2::new(
        rect.left() + pad_x + icon_w + gap,
        rect.center().y - galley.size().y * 0.5,
    );
    p.galley(text_pos, galley, fg);

    // Crisp vector down-chevron (never renders as a missing glyph box)
    let cx = rect.right() - pad_x - chev_w * 0.5;
    let cy = rect.center().y + 0.5;
    p.add(egui::Shape::line(
        vec![
            Pos2::new(cx - 3.2, cy - 1.6),
            Pos2::new(cx, cy + 1.8),
            Pos2::new(cx + 3.2, cy - 1.6),
        ],
        Stroke::new(1.4_f32, fg),
    ));

    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    egui::popup_below_widget(
        ui,
        popup_id,
        &resp,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            add_contents(ui);
        },
    );
}

/// Non-interactive CRT screen filter overlay (Static or Animated). Zero CPU cost when Off/Static.
pub fn draw_crt_overlay(ctx: &egui::Context, mode: CrtMode, theme: ThemeMode, time_secs: f64) {
    if mode == CrtMode::Off {
        return;
    }
    let closing = ctx.input(|i| i.viewport().close_requested());
    if closing {
        return;
    }
    let rect = ctx.screen_rect();
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("crt_filter_overlay"),
    ));

    // Match phosphor tint & animated refresh beam color to the active theme
    let (sheen_rgb, beam_rgb, line_rgb) = match theme {
        ThemeMode::PipBoyGreen => ((18, 72, 32), (80, 255, 140), (140, 255, 175)),
        ThemeMode::PipBoyAmber => ((72, 44, 10), (255, 185, 64), (255, 220, 140)),
        ThemeMode::PipBoyCyan => ((14, 54, 76), (80, 228, 255), (165, 242, 255)),
        ThemeMode::PipBoyWhite => ((34, 40, 36), (225, 240, 232), (242, 250, 246)),
        _ => ((18, 48, 36), (150, 245, 220), (185, 255, 235)),
    };

    // Subtle phosphor tint
    let flicker = if mode == CrtMode::Animated {
        let f = ((time_secs * 23.0).sin() * (time_secs * 7.3).sin()) as f32;
        (f * 6.0).clamp(-5.0, 6.0)
    } else {
        0.0
    };
    let sheen_alpha = (10.0 + flicker * 0.5).clamp(4.0, 20.0) as u8;
    painter.rect_filled(
        rect,
        0.0,
        Color32::from_rgba_unmultiplied(sheen_rgb.0, sheen_rgb.1, sheen_rgb.2, sheen_alpha),
    );

    // Cache horizontal scanlines & edge vignette by window dimensions so Animated mode
    // doesn't re-allocate hundreds of vertices every frame.
    let size_key = (rect.width().round() as i32, rect.height().round() as i32);
    thread_local! {
        static CRT_CACHE: std::cell::RefCell<Option<((i32, i32), egui::Mesh, egui::Mesh)>> =
            const { std::cell::RefCell::new(None) };
    }

    let push_quad = |m: &mut egui::Mesh, p0: Pos2, c0: Color32, p1: Pos2, c1: Color32, p2: Pos2, c2: Color32, p3: Pos2, c3: Color32| {
        let b = m.vertices.len() as u32;
        m.colored_vertex(p0, c0);
        m.colored_vertex(p1, c1);
        m.colored_vertex(p2, c2);
        m.colored_vertex(p3, c3);
        m.add_triangle(b, b + 1, b + 2);
        m.add_triangle(b, b + 2, b + 3);
    };

    let (scan_mesh, vig_mesh) = CRT_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        if let Some((k, ref s, ref v)) = *guard {
            if k == size_key {
                return (s.clone(), v.clone());
            }
        }
        let mut scan = egui::Mesh::default();
        let scan_col = Color32::from_rgba_unmultiplied(0, 0, 0, 36);
        let step = 3.0_f32;
        let mut y = rect.top();
        while y < rect.bottom() {
            let y2 = (y + 1.0).min(rect.bottom());
            push_quad(
                &mut scan,
                Pos2::new(rect.left(), y), scan_col,
                Pos2::new(rect.right(), y), scan_col,
                Pos2::new(rect.right(), y2), scan_col,
                Pos2::new(rect.left(), y2), scan_col,
            );
            y += step;
        }

        let vig_dark = Color32::from_rgba_unmultiplied(0, 0, 0, 88);
        let vig_clear = Color32::TRANSPARENT;
        let edge_y = (rect.height() * 0.14).clamp(24.0, 120.0);
        let edge_x = (rect.width() * 0.10).clamp(24.0, 120.0);
        let mut vig = egui::Mesh::default();
        push_quad(
            &mut vig,
            rect.left_top(), vig_dark,
            rect.right_top(), vig_dark,
            Pos2::new(rect.right(), rect.top() + edge_y), vig_clear,
            Pos2::new(rect.left(), rect.top() + edge_y), vig_clear,
        );
        push_quad(
            &mut vig,
            Pos2::new(rect.left(), rect.bottom() - edge_y), vig_clear,
            Pos2::new(rect.right(), rect.bottom() - edge_y), vig_clear,
            rect.right_bottom(), vig_dark,
            rect.left_bottom(), vig_dark,
        );
        push_quad(
            &mut vig,
            rect.left_top(), vig_dark,
            Pos2::new(rect.left() + edge_x, rect.top()), vig_clear,
            Pos2::new(rect.left() + edge_x, rect.bottom()), vig_clear,
            rect.left_bottom(), vig_dark,
        );
        push_quad(
            &mut vig,
            Pos2::new(rect.right() - edge_x, rect.top()), vig_clear,
            rect.right_top(), vig_dark,
            rect.right_bottom(), vig_dark,
            Pos2::new(rect.right() - edge_x, rect.bottom()), vig_clear,
        );

        *guard = Some((size_key, scan.clone(), vig.clone()));
        (scan, vig)
    });

    painter.add(egui::Shape::mesh(scan_mesh));
    painter.add(egui::Shape::mesh(vig_mesh));

    // Animated rolling CRT beam (compact, soft, crisp hairline) + subtle static flecks
    if mode == CrtMode::Animated {
        let vig_clear = Color32::TRANSPARENT;
        let beam_h = (rect.height() * 0.045).clamp(18.0, 38.0);
        let cycle = ((time_secs * 0.16) % 1.0) as f32;
        let by = rect.top() - beam_h + cycle * (rect.height() + beam_h * 2.0);
        let mid_y = by + beam_h * 0.5;
        let beam_mid = Color32::from_rgba_unmultiplied(beam_rgb.0, beam_rgb.1, beam_rgb.2, 10);
        let mut bm = egui::Mesh::default();
        push_quad(
            &mut bm,
            Pos2::new(rect.left(), by), vig_clear,
            Pos2::new(rect.right(), by), vig_clear,
            Pos2::new(rect.right(), mid_y), beam_mid,
            Pos2::new(rect.left(), mid_y), beam_mid,
        );
        push_quad(
            &mut bm,
            Pos2::new(rect.left(), mid_y), beam_mid,
            Pos2::new(rect.right(), mid_y), beam_mid,
            Pos2::new(rect.right(), by + beam_h), vig_clear,
            Pos2::new(rect.left(), by + beam_h), vig_clear,
        );
        painter.add(egui::Shape::mesh(bm));
        // Crisp 1px soft center scanline highlight
        painter.line_segment(
            [Pos2::new(rect.left(), mid_y), Pos2::new(rect.right(), mid_y)],
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(line_rgb.0, line_rgb.1, line_rgb.2, 16),
            ),
        );

        // Deterministic sparse phosphor snow specks (subtle & crisp)
        let frame_seed = (time_secs * 24.0) as u64;
        let mut h = frame_seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for _ in 0..18 {
            h = h.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let rx = ((h >> 16) & 0xFFFF) as f32 / 65535.0;
            h = h.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let ry = ((h >> 16) & 0xFFFF) as f32 / 65535.0;
            let px = rect.left() + rx * rect.width();
            let py = rect.top() + ry * rect.height();
            let w = 1.5 + ((h & 3) as f32);
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(px, py), egui::vec2(w, 1.0)),
                0.0,
                Color32::from_rgba_unmultiplied(210, 255, 240, 14),
            );
        }

        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
}
