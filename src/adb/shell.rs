use crate::adb::protocol::{send_command, AdbClient, AdbResult};
use crossbeam_channel::Sender;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

const ID_STDIN: u8 = 0;
const ID_STDOUT: u8 = 1;
const ID_STDERR: u8 = 2;
const ID_EXIT: u8 = 3;
#[allow(dead_code)]
const ID_WINDOW_SIZE_CHANGE: u8 = 5;

#[derive(Debug, Clone)]
pub enum ShellEvent {
    Data(Vec<u8>),
    Closed(Option<u8>),
    Error(String),
}

pub struct ShellSession {
    use_v2: bool,
    writer: Arc<Mutex<TcpStream>>,
    stop: Arc<AtomicBool>,
    reader_handle: Option<thread::JoinHandle<()>>,
}

impl ShellSession {
    /// Open an interactive ADB shell (or command stream like `logcat`).
    /// Prefers `shell,v2,TERM=xterm-256color,raw:` with automatic fallback to `shell:`.
    pub fn open(
        client: &AdbClient,
        serial: &str,
        command: Option<&str>,
        prefer_v2: bool,
        tx: Sender<ShellEvent>,
    ) -> AdbResult<Self> {
        let (stream, use_v2) = if prefer_v2 {
            match client.connect_transport_streaming(serial) {
                Ok(mut s) => {
                    let svc = match command {
                        Some(cmd) => format!("shell,v2,raw:{cmd}"),
                        None => "shell,v2,TERM=xterm-256color,raw:".to_string(),
                    };
                    match send_command(&mut s, &svc) {
                        Ok(()) => (s, true),
                        Err(_) => {
                            let mut s2 = client.connect_transport_streaming(serial)?;
                            let fallback = match command {
                                Some(cmd) => format!("shell:{cmd}"),
                                None => "shell:".to_string(),
                            };
                            send_command(&mut s2, &fallback)?;
                            (s2, false)
                        }
                    }
                }
                Err(e) => return Err(e),
            }
        } else {
            let mut s = client.connect_transport_streaming(serial)?;
            let svc = match command {
                Some(cmd) => format!("shell:{cmd}"),
                None => "shell:".to_string(),
            };
            send_command(&mut s, &svc)?;
            (s, false)
        };

        let mut reader = stream.try_clone()?;
        let writer = Arc::new(Mutex::new(stream));
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();

        let reader_handle = thread::Builder::new()
            .name("adb-shell-reader".into())
            .spawn(move || {
                if use_v2 {
                    let mut hdr = [0u8; 5];
                    loop {
                        if stop_flag.load(Ordering::Relaxed) {
                            break;
                        }
                        if let Err(e) = reader.read_exact(&mut hdr) {
                            if !stop_flag.load(Ordering::Relaxed) {
                                let _ = tx.send(ShellEvent::Error(format!("{e}")));
                            }
                            let _ = tx.send(ShellEvent::Closed(None));
                            break;
                        }
                        let id = hdr[0];
                        let len = u32::from_le_bytes(hdr[1..5].try_into().unwrap()) as usize;
                        // Cap single frame read to 4 MiB to stay resilient against corrupt streams.
                        let mut payload = vec![0u8; len.min(4 * 1024 * 1024)];
                        if !payload.is_empty() {
                            if let Err(e) = reader.read_exact(&mut payload) {
                                if !stop_flag.load(Ordering::Relaxed) {
                                    let _ = tx.send(ShellEvent::Error(format!("{e}")));
                                }
                                let _ = tx.send(ShellEvent::Closed(None));
                                break;
                            }
                        }
                        match id {
                            ID_STDOUT | ID_STDERR => {
                                let _ = tx.send(ShellEvent::Data(payload));
                            }
                            ID_EXIT => {
                                let code = payload.first().copied();
                                let _ = tx.send(ShellEvent::Closed(code));
                                break;
                            }
                            _ => {}
                        }
                    }
                } else {
                    let mut buf = [0u8; 8192];
                    loop {
                        if stop_flag.load(Ordering::Relaxed) {
                            break;
                        }
                        match reader.read(&mut buf) {
                            Ok(0) => {
                                let _ = tx.send(ShellEvent::Closed(None));
                                break;
                            }
                            Ok(n) => {
                                let _ = tx.send(ShellEvent::Data(buf[..n].to_vec()));
                            }
                            Err(e) => {
                                if !stop_flag.load(Ordering::Relaxed) {
                                    let _ = tx.send(ShellEvent::Error(format!("{e}")));
                                }
                                let _ = tx.send(ShellEvent::Closed(None));
                                break;
                            }
                        }
                    }
                }
            })
            .expect("spawn shell reader");

        Ok(Self {
            use_v2,
            writer,
            stop,
            reader_handle: Some(reader_handle),
        })
    }

    pub fn send_bytes(&self, data: &[u8]) -> AdbResult<()> {
        let mut s = self.writer.lock().unwrap();
        if self.use_v2 {
            // Frame stdin in <= 64 KiB chunks.
            for chunk in data.chunks(65_536) {
                let mut hdr = [0u8; 5];
                hdr[0] = ID_STDIN;
                hdr[1..5].copy_from_slice(&(chunk.len() as u32).to_le_bytes());
                s.write_all(&hdr)?;
                s.write_all(chunk)?;
            }
        } else {
            s.write_all(data)?;
        }
        s.flush()?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn resize(&self, cols: u16, rows: u16) -> AdbResult<()> {
        if !self.use_v2 {
            return Ok(());
        }
        let payload = format!("{}x{},0x0\0", rows.max(10), cols.max(20));
        let mut hdr = [0u8; 5];
        hdr[0] = ID_WINDOW_SIZE_CHANGE;
        hdr[1..5].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        let mut s = self.writer.lock().unwrap();
        s.write_all(&hdr)?;
        s.write_all(payload.as_bytes())?;
        s.flush()?;
        Ok(())
    }

    pub fn close(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(s) = self.writer.lock() {
            let _ = s.shutdown(Shutdown::Both);
        }
        // Detach reader thread so window/tab close never hangs the UI thread.
        let _ = self.reader_handle.take();
    }
}

impl Drop for ShellSession {
    fn drop(&mut self) {
        self.close();
    }
}
