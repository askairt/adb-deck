use crate::adb::protocol::AdbClient;
use crate::adb::root::{local_sha256, read_remote_text, root_pull_stream, RootSession};
use crate::adb::sync::SyncClient;
use egui::{ColorImage, RichText, ScrollArea, TextureHandle, TextureOptions};
use std::io::Read;
use std::path::Path;

pub const PREVIEW_TEXT_CAP: usize = 256 * 1024;
pub const PREVIEW_IMAGE_MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ApkInfo {
    pub size: u64,
    pub sha256: String,
    pub entries: usize,
    pub has_manifest: bool,
    pub strings: Vec<String>,
}

pub enum PreviewKind {
    Text(String),
    Image { image: ColorImage, width: u32, height: u32 },
    Apk(ApkInfo),
    Binary { note: String },
}

pub struct PreviewState {
    pub open: bool,
    pub title: String,
    pub path: String,
    pub loading: bool,
    pub error: Option<String>,
    pub kind: Option<PreviewKind>,
    texture: Option<TextureHandle>,
    texture_key: u64,
}

impl Default for PreviewState {
    fn default() -> Self {
        Self {
            open: false,
            title: "Preview".into(),
            path: String::new(),
            loading: false,
            error: None,
            kind: None,
            texture: None,
            texture_key: 0,
        }
    }
}

impl PreviewState {
    pub fn start_loading(&mut self, path: String, title: String) {
        self.path = path;
        self.title = title;
        self.loading = true;
        self.error = None;
        self.kind = None;
        self.texture = None;
    }

    pub fn set_result(&mut self, path: &str, result: Result<PreviewKind, String>) {
        if self.path != path {
            return;
        }
        self.loading = false;
        match result {
            Ok(k) => {
                self.kind = Some(k);
                self.texture = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        let mut close = false;
        egui::SidePanel::right("preview_panel")
            .resizable(true)
            .default_width(360.0)
            .min_width(220.0)
            .max_width(720.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Preview: {}", self.title))
                                .strong()
                                .font(egui::FontId::new(13.5, crate::ui::theme::semibold_family())),
                        )
                        .selectable(false),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("x").clicked() {
                            close = true;
                        }
                    });
                });
                ui.add(egui::Label::new(RichText::new(&self.path).small().monospace()).selectable(false));
                ui.separator();
                if self.loading {
                    ui.label(RichText::new("Loading preview...").weak());
                    return;
                }
                if let Some(err) = &self.error {
                    ui.label(RichText::new(err).color(ui.visuals().error_fg_color));
                    return;
                }
                match &self.kind {
                    Some(PreviewKind::Text(text)) => {
                        ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(text.as_str()).monospace().size(12.0),
                                )
                                .selectable(true),
                            );
                        });
                    }
                    Some(PreviewKind::Apk(info)) => {
                        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            egui::Grid::new("apk_preview_grid").num_columns(2).show(ui, |ui| {
                                ui.strong("Size:");
                                ui.label(crate::adb::format_bytes(info.size));
                                ui.end_row();
                                ui.strong("SHA-256:");
                                ui.add(egui::Label::new(RichText::new(&info.sha256).monospace().small()).selectable(true));
                                ui.end_row();
                                ui.strong("ZIP entries:");
                                ui.label(info.entries.to_string());
                                ui.end_row();
                                ui.strong("AndroidManifest:");
                                ui.label(if info.has_manifest { "present" } else { "missing" });
                                ui.end_row();
                            });
                            if !info.strings.is_empty() {
                                ui.add_space(6.0);
                                ui.strong("Manifest strings:");
                                for s in &info.strings {
                                    ui.add(egui::Label::new(RichText::new(s).monospace().small()).selectable(true));
                                }
                            }
                        });
                    }
                    Some(PreviewKind::Image { width, height, .. }) => {
                        let w = *width;
                        let h = *height;
                        // Clone image data out before mutable texture update.
                        let img_opt = match &self.kind {
                            Some(PreviewKind::Image { image, .. }) => Some(image.clone()),
                            _ => None,
                        };
                        if let Some(img) = img_opt {
                            let key = img.pixels.len() as u64 ^ (w as u64) << 32;
                            if self.texture.is_none() || self.texture_key != key {
                                self.texture = Some(ui.ctx().load_texture(
                                    "preview_image_texture",
                                    img,
                                    TextureOptions::LINEAR,
                                ));
                                self.texture_key = key;
                            }
                            ui.label(RichText::new(format!("{w} x {h} px")).small().weak());
                            if let Some(tex) = &self.texture {
                                let max_w = ui.available_width();
                                let scale = (max_w / w as f32).min(1.0);
                                ScrollArea::both().show(ui, |ui| {
                                    ui.add(
                                        egui::Image::new(tex)
                                            .fit_to_exact_size(egui::vec2(w as f32 * scale, h as f32 * scale)),
                                    );
                                });
                            }
                        }
                    }
                    Some(PreviewKind::Binary { note }) => {
                        ui.label(RichText::new(note).weak());
                    }
                    None => {
                        ui.label(RichText::new("Nothing to preview.").weak());
                    }
                }
            });
        if close {
            self.open = false;
        }
    }
}

/// Load a preview from a local file, bounded in bytes and decoded pixel dimensions.
pub fn load_preview_local(path: &Path) -> Result<PreviewKind, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        return Ok(PreviewKind::Binary { note: "Directory".into() });
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
    if ext == "apk" {
        return inspect_apk(path).map(PreviewKind::Apk);
    }
    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp") {
        if meta.len() > PREVIEW_IMAGE_MAX_BYTES {
            return Ok(PreviewKind::Binary {
                note: format!("Image too large for preview ({}).", crate::adb::format_bytes(meta.len())),
            });
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let img = image::load_from_memory(&bytes).map_err(|e| format!("Image decode failed: {e}"))?;
        // Cap dimensions to keep RAM/timestamp memory low.
        let img = if img.width() > 2048 || img.height() > 2048 {
            img.thumbnail(2048, 2048)
        } else {
            img
        };
        let (w, h) = (img.width(), img.height());
        let rgba = img.to_rgba8();
        let color = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
        return Ok(PreviewKind::Image {
            image: color,
            width: w,
            height: h,
        });
    }
    if matches!(
        ext.as_str(),
        "txt" | "json" | "xml" | "log" | "md" | "conf" | "ini" | "prop" | "sh" | "rs" | "js" | "ts" | "py" | "yml" | "yaml" | "toml" | "csv"
    ) || meta.len() <= 64 * 1024
    {
        let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; PREVIEW_TEXT_CAP];
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        buf.truncate(n);
        let mut text = String::from_utf8_lossy(&buf).into_owned();
        if meta.len() > PREVIEW_TEXT_CAP as u64 {
            text.push_str("\n\n... [truncated at 256 KiB]");
        }
        return Ok(PreviewKind::Text(text));
    }
    Ok(PreviewKind::Binary {
        note: format!("No inline preview for .{} files ({}).", ext, crate::adb::format_bytes(meta.len())),
    })
}

/// Load a remote preview by pulling into a temp file (bounded), then reusing the local loader.
#[allow(clippy::too_many_arguments)]
pub fn load_preview_remote(
    client: &AdbClient,
    serial: &str,
    root: Option<&RootSession>,
    adbd_is_root: bool,
    remote_path: &str,
    size: u64,
    cancel: &std::sync::atomic::AtomicBool,
    paused: &std::sync::atomic::AtomicBool,
) -> Result<PreviewKind, String> {
    let name = crate::adb::file_name_remote(remote_path);
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
    let known_text = matches!(
        ext.as_str(),
        "txt" | "json" | "xml" | "log" | "md" | "conf" | "ini" | "prop" | "sh" | "rs" | "js" | "ts" | "py" | "yml" | "yaml" | "toml"
    );
    if known_text && root.is_none() {
        let text = read_remote_text(client, serial, None, remote_path, PREVIEW_TEXT_CAP)
            .map_err(|e| e.to_string())?;
        return Ok(PreviewKind::Text(text));
    }
    if (ext == "apk" || matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif")) && size > PREVIEW_IMAGE_MAX_BYTES * 4 {
        return Ok(PreviewKind::Binary {
            note: format!("File too large for inline preview ({}).", crate::adb::format_bytes(size)),
        });
    }
    let tmp = std::env::temp_dir().join(format!(
        "adbdeck_preview_{}.{}",
        uuid::Uuid::new_v4().simple(),
        if ext.is_empty() { "bin" } else { &ext }
    ));
    let res = if let Some(_r) = root {
        root_pull_stream(
            client,
            serial,
            adbd_is_root,
            remote_path,
            &tmp,
            size,
            65_536,
            cancel,
            paused,
            |_| {},
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    } else {
        let mut sync = SyncClient::connect(client, serial).map_err(|e| e.to_string())?;
        let r = sync
            .pull_file(remote_path, &tmp, size, 65_536, cancel, paused, |_| {})
            .map(|_| ())
            .map_err(|e| e.to_string());
        sync.quit();
        r
    };
    let out = match res {
        Ok(()) => load_preview_local(&tmp),
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_file(&tmp);
    out
}

/// Pure-Rust APK inspection: zip central directory entry count + AndroidManifest string extraction.
pub fn inspect_apk(path: &Path) -> Result<ApkInfo, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let size = bytes.len() as u64;
    let sha256 = local_sha256(path).map_err(|e| e.to_string())?;
    let mut entries = 0usize;
    let mut has_manifest = false;
    let mut manifest_bytes: Option<Vec<u8>> = None;
    if let Some((cd_offset, cd_size, total)) = find_eocd(&bytes) {
        let mut pos = cd_offset;
        let end = (cd_offset + cd_size).min(bytes.len());
        let mut count = 0usize;
        while pos + 46 <= end && count < total {
            if read_u32(&bytes, pos) != 0x02014b50 {
                break;
            }
            let method = read_u16(&bytes, pos + 10);
            let comp_size = read_u32(&bytes, pos + 20) as usize;
            let name_len = read_u16(&bytes, pos + 28) as usize;
            let extra_len = read_u16(&bytes, pos + 30) as usize;
            let comment_len = read_u16(&bytes, pos + 32) as usize;
            let local_off = read_u32(&bytes, pos + 42) as usize;
            let name_start = pos + 46;
            if name_start + name_len > bytes.len() {
                break;
            }
            let name = String::from_utf8_lossy(&bytes[name_start..name_start + name_len]).to_string();
            entries += 1;
            if name == "AndroidManifest.xml" {
                has_manifest = true;
                if let Some(data) = read_zip_entry(&bytes, local_off, comp_size, method) {
                    manifest_bytes = Some(data);
                }
            }
            pos = name_start + name_len + extra_len + comment_len;
            count += 1;
        }
    }
    let mut strings = Vec::new();
    if let Some(m) = manifest_bytes {
        let pool = extract_axml_strings(&m);
        for s in pool {
            let clean = s.trim().to_string();
            if clean.len() >= 3
                && clean.len() <= 80
                && clean.chars().all(|c| c.is_ascii_graphic() || c == ' ')
                && ((clean.contains('.') && clean.chars().any(|c| c.is_ascii_alphabetic()))
                    || clean.to_ascii_lowercase().contains("version"))
            {
                if !strings.contains(&clean) {
                    strings.push(clean);
                }
            }
            if strings.len() >= 24 {
                break;
            }
        }
    }
    Ok(ApkInfo {
        size,
        sha256,
        entries,
        has_manifest,
        strings,
    })
}

fn read_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn find_eocd(b: &[u8]) -> Option<(usize, usize, usize)> {
    if b.len() < 22 {
        return None;
    }
    let start = b.len().saturating_sub(65_557);
    let mut i = b.len() - 22;
    loop {
        if read_u32(b, i) == 0x06054b50 {
            let total = read_u16(b, i + 10) as usize;
            let cd_size = read_u32(b, i + 12) as usize;
            let cd_off = read_u32(b, i + 16) as usize;
            return Some((cd_off, cd_size, total));
        }
        if i == start {
            break;
        }
        i -= 1;
    }
    None
}

fn read_zip_entry(bytes: &[u8], local_off: usize, comp_size: usize, method: u16) -> Option<Vec<u8>> {
    if local_off + 30 > bytes.len() || read_u32(bytes, local_off) != 0x04034b50 {
        return None;
    }
    let name_len = read_u16(bytes, local_off + 26) as usize;
    let extra_len = read_u16(bytes, local_off + 28) as usize;
    let data_start = local_off + 30 + name_len + extra_len;
    if data_start + comp_size > bytes.len() {
        return None;
    }
    let comp = &bytes[data_start..data_start + comp_size];
    match method {
        0 => Some(comp.to_vec()),
        8 => {
            let mut dec = flate2::read::DeflateDecoder::new(comp);
            let mut out = Vec::new();
            let _ = dec.read_to_end(&mut out);
            Some(out)
        }
        _ => None,
    }
}

/// Extract strings from an Android binary XML string pool (best effort, bounded).
pub fn extract_axml_strings(data: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    if data.len() < 36 {
        return out;
    }
    // String pool chunk typically begins at offset 8.
    let mut off = 8usize;
    while off + 8 <= data.len() {
        let chunk_type = read_u16(data, off);
        let header_size = read_u16(data, off + 2) as usize;
        let chunk_size = read_u32(data, off + 4) as usize;
        if chunk_size < 8 || off + chunk_size > data.len() {
            break;
        }
        if chunk_type == 0x0001 && chunk_size >= 28 {
            let string_count = read_u32(data, off + 8) as usize;
            let flags = read_u32(data, off + 16);
            let strings_start = read_u32(data, off + 20) as usize;
            let is_utf8 = (flags & 0x100) != 0;
            let offsets_base = off + header_size;
            let str_base = off + strings_start;
            for i in 0..string_count.min(4096) {
                let opos = offsets_base + i * 4;
                if opos + 4 > data.len() {
                    break;
                }
                let so = str_base + read_u32(data, opos) as usize;
                if so >= data.len() {
                    continue;
                }
                if let Some(s) = parse_axml_string(data, so, is_utf8) {
                    out.push(s);
                    if out.len() >= 512 {
                        break;
                    }
                }
            }
            break;
        }
        off += chunk_size.max(8);
    }
    out
}

fn parse_axml_string(data: &[u8], mut p: usize, utf8: bool) -> Option<String> {
    if utf8 {
        let (_u16len, n1) = read_len8(data, p)?;
        p += n1;
        let (byte_len, n2) = read_len8(data, p)?;
        p += n2;
        let end = (p + byte_len).min(data.len());
        Some(String::from_utf8_lossy(&data[p..end]).into_owned())
    } else {
        let (len, n) = read_len16(data, p)?;
        p += n;
        let end = (p + len * 2).min(data.len());
        let mut units = Vec::with_capacity(len);
        let mut i = p;
        while i + 1 < end {
            units.push(u16::from_le_bytes([data[i], data[i + 1]]));
            i += 2;
        }
        Some(String::from_utf16_lossy(&units))
    }
}

fn read_len8(data: &[u8], p: usize) -> Option<(usize, usize)> {
    if p >= data.len() {
        return None;
    }
    let b = data[p];
    if b & 0x80 != 0 {
        if p + 1 >= data.len() {
            return None;
        }
        Some(((((b & 0x7f) as usize) << 8) | data[p + 1] as usize, 2))
    } else {
        Some((b as usize, 1))
    }
}

fn read_len16(data: &[u8], p: usize) -> Option<(usize, usize)> {
    if p + 2 > data.len() {
        return None;
    }
    let v = u16::from_le_bytes([data[p], data[p + 1]]);
    if v & 0x8000 != 0 {
        if p + 4 > data.len() {
            return None;
        }
        let next = u16::from_le_bytes([data[p + 2], data[p + 3]]);
        Some(((((v & 0x7fff) as usize) << 16) | next as usize, 4))
    } else {
        Some((v as usize, 2))
    }
}
