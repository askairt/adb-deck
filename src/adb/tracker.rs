use crate::adb::protocol::{read_hex_prefixed, send_command, AdbClient};
use crossbeam_channel::Sender;
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceState {
    Device,
    Offline,
    Unauthorized,
    Recovery,
    Bootloader,
    Sideload,
    Authorizing,
    Other(String),
}

impl DeviceState {
    pub fn from_str(s: &str) -> Self {
        match s {
            "device" => Self::Device,
            "offline" => Self::Offline,
            "unauthorized" => Self::Unauthorized,
            "recovery" => Self::Recovery,
            "bootloader" => Self::Bootloader,
            "sideload" => Self::Sideload,
            "authorizing" => Self::Authorizing,
            other => Self::Other(other.to_string()),
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Device => "online",
            Self::Offline => "offline",
            Self::Unauthorized => "unauthorized",
            Self::Recovery => "recovery",
            Self::Bootloader => "bootloader",
            Self::Sideload => "sideload",
            Self::Authorizing => "authorizing",
            Self::Other(s) => s.as_str(),
        }
    }

    pub fn is_online(&self) -> bool {
        matches!(self, Self::Device | Self::Recovery)
    }
}

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub serial: String,
    pub state: DeviceState,
    pub model: Option<String>,
    #[allow(dead_code)]
    pub product: Option<String>,
    #[allow(dead_code)]
    pub device: Option<String>,
    #[allow(dead_code)]
    pub transport_id: Option<String>,
}

impl DeviceInfo {
    pub fn display_name(&self) -> String {
        if let Some(m) = &self.model {
            format!("{} ({})", m.replace('_', " "), self.serial)
        } else {
            self.serial.clone()
        }
    }

    pub fn is_wireless(&self) -> bool {
        self.serial.contains(':') || self.serial.contains("_adb-tls-connect")
    }
}

pub fn parse_devices_l(payload: &str) -> Vec<DeviceInfo> {
    let mut out = Vec::new();
    for line in payload.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let Some(state_str) = parts.next() else { continue };
        let mut model = None;
        let mut product = None;
        let mut device = None;
        let mut transport_id = None;
        for kv in parts {
            if let Some((k, v)) = kv.split_once(':') {
                match k {
                    "model" => model = Some(v.to_string()),
                    "product" => product = Some(v.to_string()),
                    "device" => device = Some(v.to_string()),
                    "transport_id" => transport_id = Some(v.to_string()),
                    _ => {}
                }
            }
        }
        out.push(DeviceInfo {
            serial: serial.to_string(),
            state: DeviceState::from_str(state_str),
            model,
            product,
            device,
            transport_id,
        });
    }
    out
}

/// Locate `adb` (or `adb.exe` on Windows) using custom setting, PATH, and standard SDK paths.
pub fn find_adb_executable(configured: &str) -> Option<PathBuf> {
    if !configured.trim().is_empty() {
        let p = PathBuf::from(configured.trim());
        if p.is_file() {
            return Some(p);
        }
    }

    let bin_name = if cfg!(windows) { "adb.exe" } else { "adb" };

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    #[cfg(windows)]
    let mut fallbacks = {
        let mut v = vec![
            PathBuf::from(r"C:\Program Files\platform-tools\adb.exe"),
            PathBuf::from(r"C:\platform-tools\adb.exe"),
            PathBuf::from(r"C:\Android\platform-tools\adb.exe"),
        ];
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            v.push(PathBuf::from(&local_app).join(r"Android\Sdk\platform-tools\adb.exe"));
        }
        v
    };

    #[cfg(not(windows))]
    let mut fallbacks = {
        let mut v = vec![
            PathBuf::from("/usr/bin/adb"),
            PathBuf::from("/usr/local/bin/adb"),
            PathBuf::from("/opt/android-sdk/platform-tools/adb"),
        ];
        if let Ok(home) = std::env::var("HOME") {
            v.push(PathBuf::from(&home).join("Android/Sdk/platform-tools/adb"));
            v.push(PathBuf::from(&home).join(".local/bin/adb"));
        }
        v
    };

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            fallbacks.insert(0, dir.join(bin_name));
            fallbacks.insert(1, dir.join("platform-tools").join(bin_name));
        }
    }
    fallbacks.into_iter().find(|p| p.is_file())
}

pub fn run_adb_cli(adb_path: &PathBuf, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(adb_path);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .map_err(|e| format!("Failed to spawn {}: {e}", adb_path.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        let combined = format!("{}{}", stdout, stderr);
        Ok(combined.trim().to_string())
    } else {
        let msg = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else {
            stdout.trim().to_string()
        };
        Err(if msg.is_empty() {
            format!("adb exited with {}", output.status)
        } else {
            msg
        })
    }
}

pub fn start_adb_server(configured_adb: &str) -> Result<PathBuf, String> {
    let adb = find_adb_executable(configured_adb)
        .ok_or_else(|| "Could not find adb.exe. Install platform-tools or set ADB path in Settings.".to_string())?;
    let _ = run_adb_cli(&adb, &["start-server"])?;
    Ok(adb)
}

#[derive(Debug, Clone)]
pub enum TrackerEvent {
    DevicesUpdated(Vec<DeviceInfo>),
    ServerStatus { connected: bool, message: String },
}

pub struct DeviceTracker {
    stop: Arc<AtomicBool>,
    active_stream: Arc<Mutex<Option<TcpStream>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl DeviceTracker {
    pub fn start(
        addr: String,
        configured_adb: String,
        tx: Sender<TrackerEvent>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let active_stream: Arc<Mutex<Option<TcpStream>>> = Arc::new(Mutex::new(None));
        let stop_flag = stop.clone();
        let stream_slot = active_stream.clone();

        let handle = thread::Builder::new()
            .name("adb-tracker".into())
            .spawn(move || {
                let client = AdbClient::new(addr, 10);
                let mut tried_start_server = false;

                while !stop_flag.load(Ordering::Relaxed) {
                    match client.connect_no_timeout() {
                        Ok(mut stream) => {
                            if stop_flag.load(Ordering::Relaxed) {
                                return;
                            }
                            if let Ok(cloned) = stream.try_clone() {
                                *stream_slot.lock().unwrap() = Some(cloned);
                            }
                            if let Err(e) = send_command(&mut stream, "host:track-devices-l") {
                                *stream_slot.lock().unwrap() = None;
                                if stop_flag.load(Ordering::Relaxed) {
                                    return;
                                }
                                let _ = tx.send(TrackerEvent::ServerStatus {
                                    connected: false,
                                    message: format!("Tracker error: {e}"),
                                });
                                thread::sleep(Duration::from_secs(2));
                                continue;
                            }
                            let _ = tx.send(TrackerEvent::ServerStatus {
                                connected: true,
                                message: "Connected to ADB server".into(),
                            });
                            tried_start_server = false;

                            loop {
                                if stop_flag.load(Ordering::Relaxed) {
                                    *stream_slot.lock().unwrap() = None;
                                    return;
                                }
                                match read_hex_prefixed(&mut stream) {
                                    Ok(payload) => {
                                        let devices = parse_devices_l(&payload);
                                        let _ = tx.send(TrackerEvent::DevicesUpdated(devices));
                                    }
                                    Err(e) => {
                                        *stream_slot.lock().unwrap() = None;
                                        if stop_flag.load(Ordering::Relaxed) {
                                            return;
                                        }
                                        let _ = tx.send(TrackerEvent::ServerStatus {
                                            connected: false,
                                            message: format!("ADB server disconnected: {e}"),
                                        });
                                        let _ = tx.send(TrackerEvent::DevicesUpdated(Vec::new()));
                                        break;
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            if stop_flag.load(Ordering::Relaxed) {
                                return;
                            }
                            if !tried_start_server {
                                tried_start_server = true;
                                let _ = tx.send(TrackerEvent::ServerStatus {
                                    connected: false,
                                    message: "Starting ADB server...".into(),
                                });
                                if let Err(start_err) = start_adb_server(&configured_adb) {
                                    let _ = tx.send(TrackerEvent::ServerStatus {
                                        connected: false,
                                        message: start_err,
                                    });
                                } else {
                                    thread::sleep(Duration::from_millis(400));
                                    continue;
                                }
                            } else {
                                let _ = tx.send(TrackerEvent::ServerStatus {
                                    connected: false,
                                    message: format!("ADB server unreachable: {e}"),
                                });
                            }
                        }
                    }

                    for _ in 0..20 {
                        if stop_flag.load(Ordering::Relaxed) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            })
            .expect("spawn adb-tracker thread");

        Self {
            stop,
            active_stream,
            handle: Some(handle),
        }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut slot) = self.active_stream.lock() {
            if let Some(s) = slot.take() {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
        // Detach instead of blocking the UI thread in h.join(): on Windows,
        // connect_timeout / start_adb_server / Winsock recv can stall shutdown
        // long enough to trigger Application Hang (Event ID 1002).
        let _ = self.handle.take();
    }
}

impl Drop for DeviceTracker {
    fn drop(&mut self) {
        self.stop();
    }
}
