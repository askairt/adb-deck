use crate::adb::shell::{ShellEvent, ShellSession};
use crate::adb::AdbClient;
use crate::config::Snippet;
use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{Color32, RichText, ScrollArea, TextEdit};
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct StyledSpan {
    pub text: String,
    pub fg: Option<Color32>,
    pub bold: bool,
}

#[derive(Debug, Clone, Default)]
pub struct TermLine {
    pub spans: Vec<StyledSpan>,
}

impl TermLine {
    pub fn plain(&self) -> String {
        let mut s = String::new();
        for sp in &self.spans {
            s.push_str(&sp.text);
        }
        s
    }

    pub fn push_char(&mut self, ch: char, fg: Option<Color32>, bold: bool) {
        if let Some(last) = self.spans.last_mut() {
            if last.fg == fg && last.bold == bold {
                last.text.push(ch);
                return;
            }
        }
        self.spans.push(StyledSpan {
            text: ch.to_string(),
            fg,
            bold,
        });
    }
}

/// Bounded ring-buffer ANSI terminal model parsed with `vte`.
struct AnsiSink {
    lines: VecDeque<TermLine>,
    current: TermLine,
    max_lines: usize,
    cur_fg: Option<Color32>,
    cur_bold: bool,
    dark_mode: bool,
}

impl AnsiSink {
    fn new(max_lines: usize, dark_mode: bool) -> Self {
        Self {
            lines: VecDeque::with_capacity(1024),
            current: TermLine::default(),
            max_lines: max_lines.max(200),
            cur_fg: None,
            cur_bold: false,
            dark_mode,
        }
    }

    fn newline(&mut self) {
        let finished = std::mem::take(&mut self.current);
        if self.lines.len() >= self.max_lines {
            self.lines.pop_front();
        }
        self.lines.push_back(finished);
    }

    fn ansi_16_color(&self, idx: u8) -> Color32 {
        if self.dark_mode {
            match idx {
                0 => Color32::from_rgb(30, 34, 42),
                1 => Color32::from_rgb(248, 113, 113),
                2 => Color32::from_rgb(74, 222, 128),
                3 => Color32::from_rgb(251, 191, 36),
                4 => Color32::from_rgb(96, 165, 250),
                5 => Color32::from_rgb(192, 132, 252),
                6 => Color32::from_rgb(56, 189, 248),
                7 => Color32::from_rgb(226, 232, 240),
                8 => Color32::from_rgb(100, 116, 139),
                9 => Color32::from_rgb(252, 165, 165),
                10 => Color32::from_rgb(134, 239, 172),
                11 => Color32::from_rgb(253, 224, 71),
                12 => Color32::from_rgb(147, 197, 253),
                13 => Color32::from_rgb(216, 180, 254),
                14 => Color32::from_rgb(125, 211, 252),
                _ => Color32::from_rgb(248, 250, 252),
            }
        } else {
            match idx {
                0 => Color32::from_rgb(15, 23, 42),
                1 => Color32::from_rgb(185, 28, 28),
                2 => Color32::from_rgb(21, 128, 61),
                3 => Color32::from_rgb(161, 98, 7),
                4 => Color32::from_rgb(29, 78, 216),
                5 => Color32::from_rgb(126, 34, 206),
                6 => Color32::from_rgb(3, 105, 161),
                7 => Color32::from_rgb(71, 85, 105),
                _ => Color32::from_rgb(30, 41, 59),
            }
        }
    }
}

impl vte::Perform for AnsiSink {
    fn print(&mut self, c: char) {
        self.current.push_char(c, self.cur_fg, self.cur_bold);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\n' => self.newline(),
            b'\r' => {
                // Carriage return resets line overwrite on progress outputs without unbounded growth.
                self.current.spans.clear();
            }
            0x08 => {
                if let Some(last) = self.current.spans.last_mut() {
                    last.text.pop();
                    if last.text.is_empty() {
                        self.current.spans.pop();
                    }
                }
            }
            b'\t' => {
                for _ in 0..4 {
                    self.current.push_char(' ', self.cur_fg, self.cur_bold);
                }
            }
            _ => {}
        }
    }

    fn csi_dispatch(
        &mut self,
        params: &vte::Params,
        _intermediates: &[u8],
        _ignore: bool,
        action: char,
    ) {
        match action {
            'm' => {
                if params.is_empty() {
                    self.cur_fg = None;
                    self.cur_bold = false;
                    return;
                }
                let mut iter = params.iter();
                while let Some(p) = iter.next() {
                    let code = p.first().copied().unwrap_or(0);
                    match code {
                        0 => {
                            self.cur_fg = None;
                            self.cur_bold = false;
                        }
                        1 => self.cur_bold = true,
                        22 => self.cur_bold = false,
                        30..=37 => self.cur_fg = Some(self.ansi_16_color((code - 30) as u8)),
                        39 => self.cur_fg = None,
                        90..=97 => self.cur_fg = Some(self.ansi_16_color((code - 90 + 8) as u8)),
                        38 => {
                            if let Some(mode) = iter.next() {
                                if mode.first() == Some(&5) {
                                    if let Some(c) = iter.next() {
                                        let idx = c.first().copied().unwrap_or(0) as u8;
                                        self.cur_fg = Some(if idx < 16 {
                                            self.ansi_16_color(idx)
                                        } else {
                                            ansi_256_color(idx)
                                        });
                                    }
                                } else if mode.first() == Some(&2) {
                                    let r = iter.next().and_then(|x| x.first().copied()).unwrap_or(0) as u8;
                                    let g = iter.next().and_then(|x| x.first().copied()).unwrap_or(0) as u8;
                                    let b = iter.next().and_then(|x| x.first().copied()).unwrap_or(0) as u8;
                                    self.cur_fg = Some(Color32::from_rgb(r, g, b));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            'J' => {
                // Clear screen
                if let Some(first) = params.iter().next() {
                    if matches!(first.first(), Some(2) | Some(3)) {
                        self.lines.clear();
                        self.current.spans.clear();
                    }
                }
            }
            'K' => {
                self.current.spans.clear();
            }
            _ => {}
        }
    }

    fn hook(&mut self, _params: &vte::Params, _intermediates: &[u8], _ignore: bool, _action: char) {}
    fn put(&mut self, _byte: u8) {}
    fn unhook(&mut self) {}
    fn osc_dispatch(&mut self, _params: &[&[u8]], _bell_terminated: bool) {}
    fn esc_dispatch(&mut self, _intermediates: &[u8], _ignore: bool, _byte: u8) {}
}

fn ansi_256_color(idx: u8) -> Color32 {
    if idx >= 232 {
        let g = (8 + (idx - 232) as u16 * 10).min(255) as u8;
        Color32::from_rgb(g, g, g)
    } else {
        let c = idx - 16;
        let r = c / 36;
        let g = (c % 36) / 6;
        let b = c % 6;
        let scale = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
        Color32::from_rgb(scale(r), scale(g), scale(b))
    }
}

pub struct TermTab {
    session: Option<ShellSession>,
    rx: Option<Receiver<ShellEvent>>,
    parser: vte::Parser,
    sink: AnsiSink,
    pub connected_serial: Option<String>,
    pub root_mode: bool,
    title: String,
    input: String,
    history: Vec<String>,
    history_idx: Option<usize>,
    auto_scroll: bool,
    status_msg: String,
    focus_input: bool,
}

impl TermTab {
    fn new(max_lines: usize, title: &str) -> Self {
        Self {
            session: None,
            rx: None,
            parser: vte::Parser::new(),
            sink: AnsiSink::new(max_lines, true),
            connected_serial: None,
            root_mode: false,
            title: title.to_string(),
            input: String::new(),
            history: Vec::new(),
            history_idx: None,
            auto_scroll: true,
            status_msg: "Disconnected".into(),
            focus_input: false,
        }
    }

    fn connect(&mut self, client: &AdbClient, serial: &str, prefer_v2: bool, root_mode: bool) {
        self.disconnect();
        let (tx, rx): (Sender<ShellEvent>, Receiver<ShellEvent>) = unbounded();
        match ShellSession::open(client, serial, None, prefer_v2, tx) {
            Ok(sess) => {
                if root_mode {
                    let _ = sess.send_bytes(b"su\n");
                }
                self.session = Some(sess);
                self.rx = Some(rx);
                self.connected_serial = Some(serial.to_string());
                self.root_mode = root_mode;
                self.title = if root_mode {
                    format!("su ({serial})")
                } else {
                    format!("shell ({serial})")
                };
                self.status_msg = if root_mode {
                    format!("Connected ({serial}) [ROOT]")
                } else {
                    format!("Connected ({serial})")
                };
                self.focus_input = true;
            }
            Err(e) => {
                self.status_msg = format!("Connect failed: {e}");
                self.append_system_line(&format!("[adb-deck] Terminal error: {e}"));
            }
        }
    }

    fn disconnect(&mut self) {
        if let Some(mut s) = self.session.take() {
            s.close();
        }
        self.rx = None;
        self.connected_serial = None;
        self.status_msg = "Disconnected".into();
    }

    fn is_connected(&self) -> bool {
        self.session.is_some()
    }

    fn send_command(&mut self, cmd: &str) {
        if let Some(sess) = &self.session {
            let line = format!("{cmd}\n");
            if let Err(e) = sess.send_bytes(line.as_bytes()) {
                self.append_system_line(&format!("[adb-deck] Send failed: {e}"));
            }
        }
    }

    fn send_raw(&mut self, bytes: &[u8]) {
        if let Some(sess) = &self.session {
            let _ = sess.send_bytes(bytes);
        }
    }

    fn poll(&mut self) -> bool {
        let mut got = false;
        let mut closed = false;
        let mut pending_sys_lines: Vec<String> = Vec::new();
        if let Some(rx) = &self.rx {
            let mut processed = 0usize;
            while processed < 256 * 1024 {
                match rx.try_recv() {
                    Ok(ShellEvent::Data(bytes)) => {
                        processed += bytes.len();
                        self.parser.advance(&mut self.sink, &bytes);
                        got = true;
                    }
                    Ok(ShellEvent::Closed(code)) => {
                        pending_sys_lines.push(format!("[adb-deck] Shell closed (exit {:?})", code));
                        closed = true;
                        got = true;
                        break;
                    }
                    Ok(ShellEvent::Error(e)) => {
                        pending_sys_lines.push(format!("[adb-deck] Stream error: {e}"));
                        got = true;
                    }
                    Err(_) => break,
                }
            }
        }
        for line in pending_sys_lines {
            self.append_system_line(&line);
        }
        if closed {
            self.session = None;
            self.rx = None;
            self.connected_serial = None;
            self.status_msg = "Disconnected".into();
        }
        got
    }

    fn clear(&mut self) {
        self.sink.lines.clear();
        self.sink.current.spans.clear();
    }

    fn export_text(&self) -> String {
        let mut out = String::new();
        for l in &self.sink.lines {
            out.push_str(&l.plain());
            out.push('\n');
        }
        if !self.sink.current.spans.is_empty() {
            out.push_str(&self.sink.current.plain());
        }
        out
    }

    fn append_system_line(&mut self, msg: &str) {
        let line = TermLine {
            spans: vec![StyledSpan {
                text: msg.to_string(),
                fg: Some(Color32::from_rgb(251, 191, 36)),
                bold: false,
            }],
        };
        if self.sink.lines.len() >= self.sink.max_lines {
            self.sink.lines.pop_front();
        }
        self.sink.lines.push_back(line);
    }

    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        client: &AdbClient,
        active_serial: Option<&str>,
        prefer_v2: bool,
        device_is_rooted: bool,
        snippets: &[Snippet],
        pal: crate::ui::theme::Palette,
    ) {
        let dark_mode = pal.dark;
        self.sink.dark_mode = dark_mode;
        // Toolbar row
        ui.horizontal_wrapped(|ui| {
            let status_color = if self.is_connected() {
                if self.root_mode {
                    Color32::from_rgb(245, 158, 11)
                } else {
                    Color32::from_rgb(74, 222, 128)
                }
            } else {
                ui.visuals().weak_text_color()
            };
            ui.label(RichText::new(&self.status_msg).color(status_color).strong().small());
            ui.separator();

            if !self.is_connected() {
                if let Some(serial) = active_serial {
                    if ui.button("Connect Shell").clicked() {
                        self.connect(client, serial, prefer_v2, false);
                    }
                    if device_is_rooted
                        && ui
                            .button(RichText::new("Connect Root (su)").color(Color32::from_rgb(245, 158, 11)))
                            .clicked()
                    {
                        self.connect(client, serial, prefer_v2, true);
                    }
                } else {
                    ui.label("No device selected");
                }
            } else {
                if ui.button("Disconnect").clicked() {
                    self.disconnect();
                }
                if ui.button("Ctrl+C").clicked() {
                    self.send_raw(&[0x03]);
                }
                if ui.button("Ctrl+D").clicked() {
                    self.send_raw(&[0x04]);
                }
                if device_is_rooted
                    && !self.root_mode
                    && ui
                        .button(RichText::new("Elevate (su)").color(Color32::from_rgb(245, 158, 11)))
                        .clicked()
                {
                    self.send_command("su");
                    self.root_mode = true;
                    if let Some(ser) = &self.connected_serial {
                        self.status_msg = format!("Connected ({ser}) [ROOT]");
                    }
                }
            }
            if ui.button("Clear").clicked() {
                self.clear();
            }
            if ui.button("Copy All").clicked() {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(self.export_text());
                }
            }
            ui.checkbox(&mut self.auto_scroll, "Follow");
            ui.separator();
            ui.label(
                RichText::new(format!("{}/{} lines", self.sink.lines.len(), self.sink.max_lines))
                    .weak()
                    .small(),
            );
        });

        // Quick snippets strip
        if !snippets.is_empty() && self.is_connected() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Snippets:").weak().small());
                for sn in snippets {
                    if ui.small_button(&sn.label).on_hover_text(&sn.command).clicked() {
                        self.send_command(&sn.command);
                    }
                }
            });
        }

        // Scrollable ANSI output area (uses palette terminal_bg)
        let bg = pal.terminal_bg;
        let default_fg = pal.text_primary;

        let avail_h = (ui.available_height() - 32.0).max(80.0);
        egui::Frame::NONE
            .fill(bg)
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_min_height(avail_h);
                ui.set_max_height(avail_h);
                let total_rows = self.sink.lines.len()
                    + if self.sink.current.spans.is_empty() { 0 } else { 1 };
                let row_h = 19.0;
                ScrollArea::vertical()
                    .id_salt(format!("term_scroll_{}", self.title))
                    .auto_shrink([false, false])
                    .stick_to_bottom(self.auto_scroll)
                    .show_rows(ui, row_h, total_rows, |ui, range| {
                        for idx in range {
                            let line = if idx < self.sink.lines.len() {
                                &self.sink.lines[idx]
                            } else {
                                &self.sink.current
                            };
                            let mut job = egui::text::LayoutJob::default();
                            for sp in &line.spans {
                                let mut fmt = egui::TextFormat {
                                    font_id: egui::FontId::monospace(13.0),
                                    color: sp.fg.unwrap_or(default_fg),
                                    ..Default::default()
                                };
                                if sp.bold {
                                    fmt.color = lighten(fmt.color);
                                }
                                job.append(&sp.text, 0.0, fmt);
                            }
                            if job.text.is_empty() {
                                job.append(
                                    " ",
                                    0.0,
                                    egui::TextFormat {
                                        font_id: egui::FontId::monospace(13.0),
                                        color: default_fg,
                                        ..Default::default()
                                    },
                                );
                            }
                            ui.label(job);
                        }
                    });
            });

        // Command input bar
        ui.horizontal(|ui| {
            let prompt = if self.root_mode { "#" } else { "$" };
            let prompt_color = if self.root_mode {
                Color32::from_rgb(245, 158, 11)
            } else {
                Color32::from_rgb(56, 189, 248)
            };
            ui.label(RichText::new(prompt).monospace().strong().color(prompt_color));
            let is_conn = self.is_connected();
            let resp = ui.add_sized(
                [ui.available_width() - 60.0, 22.0],
                TextEdit::singleline(&mut self.input)
                    .font(egui::TextStyle::Monospace)
                    .hint_text(if is_conn {
                        "Type command and press Enter (Up/Down for history)..."
                    } else {
                        "Connect shell first..."
                    }),
            );
            if self.focus_input {
                resp.request_focus();
                self.focus_input = false;
            }
            if resp.has_focus() {
                if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) && !self.history.is_empty() {
                    let next = match self.history_idx {
                        None => self.history.len() - 1,
                        Some(0) => 0,
                        Some(i) => i - 1,
                    };
                    self.history_idx = Some(next);
                    self.input = self.history[next].clone();
                } else if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    if let Some(idx) = self.history_idx {
                        if idx + 1 < self.history.len() {
                            self.history_idx = Some(idx + 1);
                            self.input = self.history[idx + 1].clone();
                        } else {
                            self.history_idx = None;
                            self.input.clear();
                        }
                    }
                }
            }
            let submit = (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                || ui.button("Send").clicked();
            if submit && self.is_connected() {
                let cmd = std::mem::take(&mut self.input);
                if !cmd.trim().is_empty() && self.history.last() != Some(&cmd) {
                    self.history.push(cmd.clone());
                    if self.history.len() > 200 {
                        self.history.remove(0);
                    }
                }
                self.history_idx = None;
                self.send_command(&cmd);
                self.auto_scroll = true;
                resp.request_focus();
            }
        });
    }
}

pub struct TerminalPanel {
    tabs: Vec<TermTab>,
    active: usize,
    max_lines: usize,
    tab_seq: usize,
}

impl TerminalPanel {
    pub fn new(max_lines: usize) -> Self {
        let max_lines = max_lines.max(200);
        Self {
            tabs: vec![TermTab::new(max_lines, "Shell 1")],
            active: 0,
            max_lines,
            tab_seq: 1,
        }
    }

    pub fn set_limits(&mut self, max_lines: usize, dark_mode: bool) {
        self.max_lines = max_lines.max(200);
        for t in &mut self.tabs {
            t.sink.max_lines = self.max_lines;
            t.sink.dark_mode = dark_mode;
            while t.sink.lines.len() > t.sink.max_lines {
                t.sink.lines.pop_front();
            }
        }
    }

    pub fn is_connected(&self) -> bool {
        self.tabs.iter().any(|t| t.is_connected())
    }

    pub fn poll(&mut self) -> bool {
        let mut got = false;
        for t in &mut self.tabs {
            if t.poll() {
                got = true;
            }
        }
        got
    }

    pub fn disconnect(&mut self) {
        for t in &mut self.tabs {
            t.disconnect();
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        client: &AdbClient,
        active_serial: Option<&str>,
        prefer_v2: bool,
        device_is_rooted: bool,
        snippets: &[Snippet],
        pal: crate::ui::theme::Palette,
    ) {
        let mut switch_to: Option<usize> = None;
        let mut close_idx: Option<usize> = None;
        let mut add_shell = false;
        let mut add_root = false;
        let labels: Vec<String> = self.tabs.iter().map(|t| t.title.clone()).collect();
        ui.horizontal_wrapped(|ui| {
            for (i, lbl) in labels.iter().enumerate() {
                if ui.selectable_label(i == self.active, RichText::new(lbl).small()).clicked() {
                    switch_to = Some(i);
                }
                if self.tabs.len() > 1 && ui.small_button("x").clicked() {
                    close_idx = Some(i);
                }
            }
            ui.separator();
            if ui
                .add_enabled(active_serial.is_some(), egui::Button::new("+ Shell").small())
                .clicked()
            {
                add_shell = true;
            }
            if ui
                .add_enabled(
                    active_serial.is_some() && device_is_rooted,
                    egui::Button::new(RichText::new("+ Root su").small().color(Color32::from_rgb(245, 158, 11))),
                )
                .clicked()
            {
                add_root = true;
            }
        });
        if let Some(i) = close_idx {
            let mut t = self.tabs.remove(i);
            t.disconnect();
            if self.active >= self.tabs.len() {
                self.active = self.tabs.len().saturating_sub(1);
            }
            if i <= self.active && self.active > 0 {
                self.active -= 1;
            }
        } else if let Some(i) = switch_to {
            self.active = i;
        }
        if add_shell || add_root {
            self.tab_seq += 1;
            let title = format!("Shell {}", self.tab_seq);
            self.tabs.push(TermTab::new(self.max_lines, &title));
            self.active = self.tabs.len() - 1;
            if let Some(serial) = active_serial {
                self.tabs[self.active].connect(client, serial, prefer_v2, add_root);
            }
        }
        ui.separator();
        if self.active < self.tabs.len() {
            self.tabs[self.active].ui(
                ui,
                client,
                active_serial,
                prefer_v2,
                device_is_rooted,
                snippets,
                pal,
            );
        }
    }
}

fn lighten(c: Color32) -> Color32 {
    Color32::from_rgb(
        c.r().saturating_add(24),
        c.g().saturating_add(24),
        c.b().saturating_add(24),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Verbose,
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
}

impl LogLevel {
    fn from_line(line: &str) -> Self {
        // Threadtime format: `MM-DD HH:MM:SS.mmm PID TID L TAG: msg`
        let bytes = line.as_bytes();
        if bytes.len() > 32 {
            for part in line.split_whitespace().take(6) {
                if part.len() == 1 {
                    return match part {
                        "V" => Self::Verbose,
                        "D" => Self::Debug,
                        "I" => Self::Info,
                        "W" => Self::Warn,
                        "E" => Self::Error,
                        "F" | "A" => Self::Fatal,
                        _ => continue,
                    };
                }
            }
        }
        Self::Info
    }

    fn color(self, dark_mode: bool) -> Color32 {
        match (self, dark_mode) {
            (Self::Verbose, true) => Color32::from_rgb(148, 163, 184),
            (Self::Debug, true) => Color32::from_rgb(96, 165, 250),
            (Self::Info, true) => Color32::from_rgb(134, 239, 172),
            (Self::Warn, true) => Color32::from_rgb(251, 191, 36),
            (Self::Error, true) => Color32::from_rgb(248, 113, 113),
            (Self::Fatal, true) => Color32::from_rgb(244, 63, 94),
            (Self::Verbose, false) => Color32::from_rgb(100, 116, 139),
            (Self::Debug, false) => Color32::from_rgb(29, 78, 216),
            (Self::Info, false) => Color32::from_rgb(21, 128, 61),
            (Self::Warn, false) => Color32::from_rgb(180, 83, 9),
            (Self::Error, false) => Color32::from_rgb(185, 28, 28),
            (Self::Fatal, false) => Color32::from_rgb(159, 18, 57),
        }
    }
}

pub struct LogcatPanel {
    session: Option<ShellSession>,
    rx: Option<Receiver<ShellEvent>>,
    lines: VecDeque<(LogLevel, String)>,
    partial: String,
    max_lines: usize,
    paused: bool,
    auto_scroll: bool,
    filter: String,
    min_level: LogLevel,
    status_msg: String,
}

impl LogcatPanel {
    pub fn new(max_lines: usize) -> Self {
        Self {
            session: None,
            rx: None,
            lines: VecDeque::with_capacity(2048),
            partial: String::new(),
            max_lines: max_lines.max(500),
            paused: false,
            auto_scroll: true,
            filter: String::new(),
            min_level: LogLevel::Verbose,
            status_msg: "Stopped".into(),
        }
    }

    pub fn set_max_lines(&mut self, max_lines: usize) {
        self.max_lines = max_lines.max(500);
        while self.lines.len() > self.max_lines {
            self.lines.pop_front();
        }
    }

    pub fn start(&mut self, client: &AdbClient, serial: &str, prefer_v2: bool) {
        self.stop();
        let (tx, rx) = unbounded();
        match ShellSession::open(client, serial, Some("logcat -v threadtime"), prefer_v2, tx) {
            Ok(sess) => {
                self.session = Some(sess);
                self.rx = Some(rx);
                self.paused = false;
                self.status_msg = format!("Streaming ({serial})");
            }
            Err(e) => {
                self.status_msg = format!("Failed: {e}");
            }
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut s) = self.session.take() {
            s.close();
        }
        self.rx = None;
        self.status_msg = "Stopped".into();
    }

    pub fn poll(&mut self) -> bool {
        let mut got = false;
        let mut closed = false;
        if let Some(rx) = &self.rx {
            let mut processed = 0usize;
            while processed < 256 * 1024 {
                match rx.try_recv() {
                    Ok(ShellEvent::Data(bytes)) => {
                        processed += bytes.len();
                        if !self.paused {
                            let s = String::from_utf8_lossy(&bytes);
                            self.partial.push_str(&s);
                            while let Some(pos) = self.partial.find('\n') {
                                let line = self.partial[..pos].trim_end_matches('\r').to_string();
                                self.partial.drain(..=pos);
                                let lvl = LogLevel::from_line(&line);
                                if self.lines.len() >= self.max_lines {
                                    self.lines.pop_front();
                                }
                                self.lines.push_back((lvl, line));
                            }
                            got = true;
                        }
                    }
                    Ok(ShellEvent::Closed(_)) => {
                        closed = true;
                        got = true;
                        break;
                    }
                    Ok(ShellEvent::Error(_)) => {}
                    Err(_) => break,
                }
            }
        }
        if closed {
            self.session = None;
            self.rx = None;
            self.status_msg = "Stopped".into();
        }
        got
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        client: &AdbClient,
        active_serial: Option<&str>,
        prefer_v2: bool,
        dark_mode: bool,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&self.status_msg).small().strong());
            ui.separator();
            if self.session.is_none() {
                if let Some(serial) = active_serial {
                    if ui.button("Start Logcat").clicked() {
                        self.start(client, serial, prefer_v2);
                    }
                }
            } else {
                if ui.button("Stop").clicked() {
                    self.stop();
                }
                if ui.button(if self.paused { "Resume" } else { "Pause" }).clicked() {
                    self.paused = !self.paused;
                }
            }
            if ui.button("Clear").clicked() {
                self.lines.clear();
            }
            if ui.button("Export .txt").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("logcat.txt")
                    .add_filter("Text", &["txt", "log"])
                    .save_file()
                {
                    let content: String = self
                        .lines
                        .iter()
                        .map(|(_, l)| l.as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    let _ = std::fs::write(path, content);
                }
            }
            ui.separator();
            ui.label("Min:");
            egui::ComboBox::from_id_salt("logcat_lvl")
                .width(72.0)
                .selected_text(format!("{:?}", self.min_level))
                .show_ui(ui, |ui| {
                    for l in [
                        LogLevel::Verbose,
                        LogLevel::Debug,
                        LogLevel::Info,
                        LogLevel::Warn,
                        LogLevel::Error,
                        LogLevel::Fatal,
                    ] {
                        ui.selectable_value(&mut self.min_level, l, format!("{l:?}"));
                    }
                });
            ui.add(
                TextEdit::singleline(&mut self.filter)
                    .desired_width(180.0)
                    .hint_text("Filter tag/text..."),
            );
            ui.checkbox(&mut self.auto_scroll, "Follow");
            ui.label(RichText::new(format!("{}/{}", self.lines.len(), self.max_lines)).weak().small());
        });

        let fl = self.filter.to_lowercase();
        let filtered: Vec<&(LogLevel, String)> = self
            .lines
            .iter()
            .filter(|(lvl, line)| {
                *lvl >= self.min_level && (fl.is_empty() || line.to_lowercase().contains(&fl))
            })
            .collect();

        let bg = if dark_mode {
            Color32::from_rgb(13, 17, 23)
        } else {
            Color32::from_rgb(248, 250, 252)
        };
        let avail_h = ui.available_height().max(80.0);
        egui::Frame::NONE
            .fill(bg)
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_min_height(avail_h);
                ui.set_max_height(avail_h);
                ScrollArea::vertical()
                    .id_salt("logcat_scroll")
                    .auto_shrink([false, false])
                    .stick_to_bottom(self.auto_scroll)
                    .show_rows(ui, 18.5, filtered.len(), |ui, range| {
                        for idx in range {
                            let (lvl, line) = filtered[idx];
                            ui.label(
                                RichText::new(line)
                                    .monospace()
                                    .size(12.5)
                                    .color(lvl.color(dark_mode)),
                            );
                        }
                    });
            });
    }
}
