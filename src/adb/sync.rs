use crate::adb::protocol::{read_u32_le_prefixed_string, AdbClient, AdbError, AdbResult};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::net::TcpStream;
use crate::adb::protocol::send_command;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// ADB SYNC protocol caps DATA payload chunks at 64 KiB.
pub const SYNC_DATA_MAX: usize = 65_536;

#[derive(Debug, Clone)]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    pub mode: u32,
    pub size: u64,
    pub mtime: i64,
    pub uid: u32,
    pub gid: u32,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub symlink_target: Option<String>,
    pub owner_name: Option<String>,
    pub group_name: Option<String>,
}

impl RemoteEntry {
    #[allow(dead_code)]
    pub fn is_dir_or_link(&self) -> bool {
        self.is_dir
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TransferProgress {
    pub transferred: u64,
    pub total: u64,
}

pub struct SyncClient {
    stream: TcpStream,
}

impl SyncClient {
    pub fn connect(client: &AdbClient, serial: &str) -> AdbResult<Self> {
        let stream = client.open_sync(serial)?;
        Ok(Self { stream })
    }

    #[allow(dead_code)]
    pub fn from_stream(stream: TcpStream) -> Self {
        Self { stream }
    }

    pub fn quit(mut self) {
        let _ = self.stream.write_all(b"QUIT\0\0\0\0");
        let _ = self.stream.flush();
    }

    fn send_req(&mut self, id: &[u8; 4], arg: &str) -> AdbResult<()> {
        let bytes = arg.as_bytes();
        let mut header = [0u8; 8];
        header[..4].copy_from_slice(id);
        header[4..8].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        self.stream.write_all(&header)?;
        self.stream.write_all(bytes)?;
        self.stream.flush()?;
        Ok(())
    }

    /// List directory entries using `LIS2` (64-bit sizes) with automatic fallback to `LIST`.
    pub fn list_dir(&mut self, path: &str, use_v2: bool) -> AdbResult<Vec<RemoteEntry>> {
        if use_v2 {
            match self.list_dir_v2(path) {
                Ok(entries) => return Ok(entries),
                Err(AdbError::Io(e)) => return Err(AdbError::Io(e)),
                Err(_) => {
                    // Caller might hit older adbd; caller should reopen if needed.
                }
            }
        }
        self.list_dir_v1(path)
    }

    pub fn list_dir_v2(&mut self, path: &str) -> AdbResult<Vec<RemoteEntry>> {
        self.send_req(b"LIS2", path)?;
        let mut entries = Vec::new();
        let base = path.trim_end_matches('/');

        loop {
            let mut id = [0u8; 4];
            self.stream.read_exact(&mut id)?;
            match &id {
                b"DNT2" => {
                    let mut fixed = [0u8; 72];
                    self.stream.read_exact(&mut fixed)?;
                    let error = u32::from_le_bytes(fixed[0..4].try_into().unwrap());
                    let mode = u32::from_le_bytes(fixed[20..24].try_into().unwrap());
                    let uid = u32::from_le_bytes(fixed[28..32].try_into().unwrap());
                    let gid = u32::from_le_bytes(fixed[32..36].try_into().unwrap());
                    let size = u64::from_le_bytes(fixed[36..44].try_into().unwrap());
                    let mtime = i64::from_le_bytes(fixed[52..60].try_into().unwrap());
                    let namelen = u32::from_le_bytes(fixed[68..72].try_into().unwrap());
                    let name = read_u32_le_prefixed_string(&mut self.stream, namelen)?;
                    if error != 0 || name == "." || name == ".." {
                        continue;
                    }
                    let full_path = if base.is_empty() {
                        format!("/{name}")
                    } else {
                        format!("{base}/{name}")
                    };
                    let ftype = mode & 0o170000;
                    entries.push(RemoteEntry {
                        name,
                        path: full_path,
                        mode,
                        size,
                        mtime,
                        uid,
                        gid,
                        is_dir: ftype == 0o040000,
                        is_symlink: ftype == 0o120000,
                        symlink_target: None,
                        owner_name: None,
                        group_name: None,
                    });
                }
                b"DONE" => {
                    let mut rest = [0u8; 72];
                    self.stream.read_exact(&mut rest)?;
                    break;
                }
                b"FAIL" => {
                    let mut lbuf = [0u8; 4];
                    self.stream.read_exact(&mut lbuf)?;
                    let len = u32::from_le_bytes(lbuf);
                    let msg = read_u32_le_prefixed_string(&mut self.stream, len)?;
                    return Err(AdbError::Fail(msg));
                }
                other => {
                    return Err(AdbError::Protocol(format!(
                        "Unexpected LIS2 entry id: {:?}",
                        String::from_utf8_lossy(other)
                    )));
                }
            }
        }
        Ok(entries)
    }

    pub fn list_dir_v1(&mut self, path: &str) -> AdbResult<Vec<RemoteEntry>> {
        self.send_req(b"LIST", path)?;
        let mut entries = Vec::new();
        let base = path.trim_end_matches('/');

        loop {
            let mut id = [0u8; 4];
            self.stream.read_exact(&mut id)?;
            match &id {
                b"DENT" => {
                    let mut fixed = [0u8; 16];
                    self.stream.read_exact(&mut fixed)?;
                    let mode = u32::from_le_bytes(fixed[0..4].try_into().unwrap());
                    let size = u32::from_le_bytes(fixed[4..8].try_into().unwrap()) as u64;
                    let mtime = u32::from_le_bytes(fixed[8..12].try_into().unwrap()) as i64;
                    let namelen = u32::from_le_bytes(fixed[12..16].try_into().unwrap());
                    let name = read_u32_le_prefixed_string(&mut self.stream, namelen)?;
                    if name == "." || name == ".." {
                        continue;
                    }
                    let full_path = if base.is_empty() {
                        format!("/{name}")
                    } else {
                        format!("{base}/{name}")
                    };
                    let ftype = mode & 0o170000;
                    entries.push(RemoteEntry {
                        name,
                        path: full_path,
                        mode,
                        size,
                        mtime,
                        uid: 0,
                        gid: 0,
                        is_dir: ftype == 0o040000,
                        is_symlink: ftype == 0o120000,
                        symlink_target: None,
                        owner_name: None,
                        group_name: None,
                    });
                }
                b"DONE" => {
                    let mut rest = [0u8; 16];
                    self.stream.read_exact(&mut rest)?;
                    break;
                }
                b"FAIL" => {
                    let mut lbuf = [0u8; 4];
                    self.stream.read_exact(&mut lbuf)?;
                    let len = u32::from_le_bytes(lbuf);
                    let msg = read_u32_le_prefixed_string(&mut self.stream, len)?;
                    return Err(AdbError::Fail(msg));
                }
                other => {
                    return Err(AdbError::Protocol(format!(
                        "Unexpected LIST entry id: {:?}",
                        String::from_utf8_lossy(other)
                    )));
                }
            }
        }
        Ok(entries)
    }

    /// Stat a single path using `STA2` (64-bit) or `STAT` (32-bit). Returns `Ok(None)` if missing.
    pub fn stat(&mut self, path: &str, use_v2: bool) -> AdbResult<Option<RemoteEntry>> {
        if use_v2 {
            self.send_req(b"STA2", path)?;
            let mut id = [0u8; 4];
            self.stream.read_exact(&mut id)?;
            match &id {
                b"STA2" => {
                    let mut fixed = [0u8; 68];
                    self.stream.read_exact(&mut fixed)?;
                    let error = u32::from_le_bytes(fixed[0..4].try_into().unwrap());
                    let mode = u32::from_le_bytes(fixed[20..24].try_into().unwrap());
                    let uid = u32::from_le_bytes(fixed[28..32].try_into().unwrap());
                    let gid = u32::from_le_bytes(fixed[32..36].try_into().unwrap());
                    let size = u64::from_le_bytes(fixed[36..44].try_into().unwrap());
                    let mtime = i64::from_le_bytes(fixed[52..60].try_into().unwrap());
                    if error != 0 || mode == 0 {
                        return Ok(None);
                    }
                    let ftype = mode & 0o170000;
                    Ok(Some(RemoteEntry {
                        name: crate::adb::file_name_remote(path).to_string(),
                        path: path.to_string(),
                        mode,
                        size,
                        mtime,
                        uid,
                        gid,
                        is_dir: ftype == 0o040000,
                        is_symlink: ftype == 0o120000,
                        symlink_target: None,
                        owner_name: None,
                        group_name: None,
                    }))
                }
                b"FAIL" => {
                    let mut lbuf = [0u8; 4];
                    self.stream.read_exact(&mut lbuf)?;
                    let len = u32::from_le_bytes(lbuf);
                    let msg = read_u32_le_prefixed_string(&mut self.stream, len)?;
                    Err(AdbError::Fail(msg))
                }
                other => Err(AdbError::Protocol(format!(
                    "Unexpected STA2 id: {:?}",
                    String::from_utf8_lossy(other)
                ))),
            }
        } else {
            self.send_req(b"STAT", path)?;
            let mut id = [0u8; 4];
            self.stream.read_exact(&mut id)?;
            match &id {
                b"STAT" => {
                    let mut fixed = [0u8; 12];
                    self.stream.read_exact(&mut fixed)?;
                    let mode = u32::from_le_bytes(fixed[0..4].try_into().unwrap());
                    let size = u32::from_le_bytes(fixed[4..8].try_into().unwrap()) as u64;
                    let mtime = u32::from_le_bytes(fixed[8..12].try_into().unwrap()) as i64;
                    if mode == 0 && size == 0 && mtime == 0 {
                        return Ok(None);
                    }
                    let ftype = mode & 0o170000;
                    Ok(Some(RemoteEntry {
                        name: crate::adb::file_name_remote(path).to_string(),
                        path: path.to_string(),
                        mode,
                        size,
                        mtime,
                        uid: 0,
                        gid: 0,
                        is_dir: ftype == 0o040000,
                        is_symlink: ftype == 0o120000,
                        symlink_target: None,
                        owner_name: None,
                        group_name: None,
                    }))
                }
                b"FAIL" => {
                    let mut lbuf = [0u8; 4];
                    self.stream.read_exact(&mut lbuf)?;
                    let len = u32::from_le_bytes(lbuf);
                    let msg = read_u32_le_prefixed_string(&mut self.stream, len)?;
                    Err(AdbError::Fail(msg))
                }
                other => Err(AdbError::Protocol(format!(
                    "Unexpected STAT id: {:?}",
                    String::from_utf8_lossy(other)
                ))),
            }
        }
    }

    /// Stream a local file to the Android device in constant memory (64 KiB SYNC DATA frames).
    pub fn push_file<F>(
        &mut self,
        local_path: &Path,
        remote_path: &str,
        mode: u32,
        io_buf_bytes: usize,
        cancel: &AtomicBool,
        paused: &AtomicBool,
        on_progress: F,
    ) -> AdbResult<u64>
    where
        F: FnMut(TransferProgress),
    {
        self.push_file_limited(local_path, remote_path, mode, io_buf_bytes, cancel, paused, 0.0, on_progress)
    }

    /// Stream a local file with optional bandwidth pacing (`rate_bps == 0.0` = unlimited).
    #[allow(clippy::too_many_arguments)]
    pub fn push_file_limited<F>(
        &mut self,
        local_path: &Path,
        remote_path: &str,
        mode: u32,
        io_buf_bytes: usize,
        cancel: &AtomicBool,
        paused: &AtomicBool,
        rate_bps: f64,
        mut on_progress: F,
    ) -> AdbResult<u64>
    where
        F: FnMut(TransferProgress),
    {
        let meta = fs::metadata(local_path)?;
        let total = meta.len();
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as u32)
            .unwrap_or_else(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs() as u32)
                    .unwrap_or(0)
            });

        let file = File::open(local_path)?;
        let mut reader = BufReader::with_capacity(io_buf_bytes.max(SYNC_DATA_MAX), file);

        let spec = format!("{remote_path},{mode}");
        self.send_req(b"SEND", &spec)?;

        let mut frame = vec![0u8; 8 + SYNC_DATA_MAX];
        frame[..4].copy_from_slice(b"DATA");
        let mut sent: u64 = 0;
        let mut last_cb = Instant::now();
        let mut push_started = Instant::now();

        on_progress(TransferProgress {
            transferred: 0,
            total,
        });

        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = self.stream.shutdown(std::net::Shutdown::Both);
                return Err(AdbError::Cancelled);
            }
            while paused.load(Ordering::Relaxed) {
                if cancel.load(Ordering::Relaxed) {
                    let _ = self.stream.shutdown(std::net::Shutdown::Both);
                    return Err(AdbError::Cancelled);
                }
                std::thread::sleep(Duration::from_millis(50));
            }

            let n = reader.read(&mut frame[8..8 + SYNC_DATA_MAX])?;
            if n == 0 {
                break;
            }
            frame[4..8].copy_from_slice(&(n as u32).to_le_bytes());
            self.stream.write_all(&frame[..8 + n])?;
            sent += n as u64;
            if rate_bps > 0.0 && !paced_wait(sent, &mut push_started, rate_bps, cancel) {
                let _ = self.stream.shutdown(std::net::Shutdown::Both);
                return Err(AdbError::Cancelled);
            }

            if last_cb.elapsed() >= Duration::from_millis(25) || sent == total {
                on_progress(TransferProgress {
                    transferred: sent,
                    total,
                });
                last_cb = Instant::now();
            }
        }

        let mut done = [0u8; 8];
        done[..4].copy_from_slice(b"DONE");
        done[4..8].copy_from_slice(&mtime.to_le_bytes());
        self.stream.write_all(&done)?;
        self.stream.flush()?;

        let mut resp_id = [0u8; 4];
        self.stream.read_exact(&mut resp_id)?;
        let mut resp_len = [0u8; 4];
        self.stream.read_exact(&mut resp_len)?;
        let len = u32::from_le_bytes(resp_len);

        match &resp_id {
            b"OKAY" => {
                on_progress(TransferProgress {
                    transferred: sent,
                    total: sent.max(total),
                });
                Ok(sent)
            }
            b"FAIL" => {
                let msg = read_u32_le_prefixed_string(&mut self.stream, len)?;
                Err(AdbError::Fail(msg))
            }
            other => Err(AdbError::Protocol(format!(
                "Unexpected SEND response: {:?}",
                String::from_utf8_lossy(other)
            ))),
        }
    }

    /// Stream a remote file to local disk in constant memory. Cleans up partial file on error/cancel.
    pub fn pull_file<F>(
        &mut self,
        remote_path: &str,
        local_path: &Path,
        expected_size: u64,
        io_buf_bytes: usize,
        cancel: &AtomicBool,
        paused: &AtomicBool,
        on_progress: F,
    ) -> AdbResult<u64>
    where
        F: FnMut(TransferProgress),
    {
        self.pull_file_limited(remote_path, local_path, expected_size, io_buf_bytes, cancel, paused, 0.0, on_progress)
    }

    /// Stream a remote file with optional bandwidth pacing (`rate_bps == 0.0` = unlimited).
    #[allow(clippy::too_many_arguments)]
    pub fn pull_file_limited<F>(
        &mut self,
        remote_path: &str,
        local_path: &Path,
        expected_size: u64,
        io_buf_bytes: usize,
        cancel: &AtomicBool,
        paused: &AtomicBool,
        rate_bps: f64,
        mut on_progress: F,
    ) -> AdbResult<u64>
    where
        F: FnMut(TransferProgress),
    {
        if let Some(parent) = local_path.parent() {
            fs::create_dir_all(parent)?;
        }

        self.send_req(b"RECV", remote_path)?;

        let file = File::create(local_path)?;
        let mut writer = BufWriter::with_capacity(io_buf_bytes.max(SYNC_DATA_MAX), file);
        let mut chunk = vec![0u8; SYNC_DATA_MAX];
        let mut received: u64 = 0;
        let mut last_cb = Instant::now();
        let mut pull_started = Instant::now();

        on_progress(TransferProgress {
            transferred: 0,
            total: expected_size,
        });

        let result: AdbResult<u64> = (|| {
            loop {
                if cancel.load(Ordering::Relaxed) {
                    let _ = self.stream.shutdown(std::net::Shutdown::Both);
                    return Err(AdbError::Cancelled);
                }
                while paused.load(Ordering::Relaxed) {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = self.stream.shutdown(std::net::Shutdown::Both);
                        return Err(AdbError::Cancelled);
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }

                let mut hdr = [0u8; 8];
                self.stream.read_exact(&mut hdr)?;
                let id = &hdr[..4];
                let len = u32::from_le_bytes(hdr[4..8].try_into().unwrap()) as usize;

                match id {
                    b"DATA" => {
                        let mut remaining = len;
                        while remaining > 0 {
                            let take = remaining.min(chunk.len());
                            self.stream.read_exact(&mut chunk[..take])?;
                            writer.write_all(&chunk[..take])?;
                            remaining -= take;
                            received += take as u64;
                        }
                        if rate_bps > 0.0 && !paced_wait(received, &mut pull_started, rate_bps, cancel) {
                            let _ = self.stream.shutdown(std::net::Shutdown::Both);
                            return Err(AdbError::Cancelled);
                        }
                        if last_cb.elapsed() >= Duration::from_millis(25)
                            || (expected_size > 0 && received >= expected_size)
                        {
                            on_progress(TransferProgress {
                                transferred: received,
                                total: expected_size.max(received),
                            });
                            last_cb = Instant::now();
                        }
                    }
                    b"DONE" => {
                        writer.flush()?;
                        on_progress(TransferProgress {
                            transferred: received,
                            total: received,
                        });
                        return Ok(received);
                    }
                    b"FAIL" => {
                        let msg = read_u32_le_prefixed_string(&mut self.stream, len as u32)?;
                        return Err(AdbError::Fail(msg));
                    }
                    other => {
                        return Err(AdbError::Protocol(format!(
                            "Unexpected RECV id: {:?}",
                            String::from_utf8_lossy(other)
                        )));
                    }
                }
            }
        })();

        if result.is_err() {
            drop(writer);
            let _ = fs::remove_file(local_path);
        }
        result
    }
}


/// Resume planning: returns the byte offset to resume from when a partial destination exists.
#[allow(dead_code)]
pub fn resume_offset(total: u64, existing: u64) -> Option<u64> {
    if existing > 0 && existing < total {
        Some(existing)
    } else {
        None
    }
}

/// Pacing helper: sleeps until `transferred / rate_bps` wall time has elapsed.
/// Returns `false` if cancellation is requested while waiting.
pub fn paced_wait(transferred: u64, started: &mut Instant, rate_bps: f64, cancel: &AtomicBool) -> bool {
    if rate_bps <= 0.0 || !rate_bps.is_finite() {
        return true;
    }
    let target = Duration::from_secs_f64(transferred as f64 / rate_bps);
    let elapsed = started.elapsed();
    if target <= elapsed {
        return true;
    }
    let mut remaining = target - elapsed;
    while remaining > Duration::from_millis(2) {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let step = remaining.min(Duration::from_millis(20));
        std::thread::sleep(step);
        remaining = remaining.saturating_sub(step);
    }
    !cancel.load(Ordering::Relaxed)
}

/// Pure math helper used by the bandwidth limiter UI/tests: delay needed after `transferred` bytes.
#[allow(dead_code)]
pub fn throttle_delay_secs(transferred: u64, elapsed_secs: f64, rate_bps: f64) -> f64 {
    if rate_bps <= 0.0 || !rate_bps.is_finite() {
        return 0.0;
    }
    let target = transferred as f64 / rate_bps;
    (target - elapsed_secs).max(0.0)
}

/// Resume a pull by streaming the remote file from `offset` using `tail -c +<offset+1>`.
/// Appends to an existing partial local file (constant memory).
#[allow(clippy::too_many_arguments)]
pub fn pull_resume_shell<F>(
    client: &AdbClient,
    serial: &str,
    remote_path: &str,
    local_path: &Path,
    offset: u64,
    expected_size: u64,
    io_buf_bytes: usize,
    cancel: &AtomicBool,
    paused: &AtomicBool,
    rate_bps: f64,
    mut on_progress: F,
) -> AdbResult<u64>
where
    F: FnMut(TransferProgress),
{
    if let Some(parent) = local_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut s = client.connect_transport(serial)?;
    let q = crate::adb::shell_quote(remote_path);
    send_command(&mut s, &format!("shell:tail -c +{} {}", offset.saturating_add(1), q))?;

    let file = OpenOptions::new().create(true).append(true).open(local_path)?;
    let mut writer = BufWriter::with_capacity(io_buf_bytes.max(SYNC_DATA_MAX), file);
    let mut buf = vec![0u8; SYNC_DATA_MAX];
    let mut received = offset;
    let mut last_cb = Instant::now();
    let mut started = Instant::now();

    on_progress(TransferProgress { transferred: received, total: expected_size.max(received) });

    let res: AdbResult<u64> = (|| loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = s.shutdown(std::net::Shutdown::Both);
            return Err(AdbError::Cancelled);
        }
        while paused.load(Ordering::Relaxed) {
            if cancel.load(Ordering::Relaxed) {
                let _ = s.shutdown(std::net::Shutdown::Both);
                return Err(AdbError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let n = s.read(&mut buf)?;
        if n == 0 {
            writer.flush()?;
            on_progress(TransferProgress { transferred: received, total: expected_size.max(received) });
            return Ok(received);
        }
        writer.write_all(&buf[..n])?;
        received += n as u64;
        if rate_bps > 0.0 && !paced_wait(received - offset, &mut started, rate_bps, cancel) {
            let _ = s.shutdown(std::net::Shutdown::Both);
            return Err(AdbError::Cancelled);
        }
        if last_cb.elapsed() >= Duration::from_millis(25) {
            on_progress(TransferProgress { transferred: received, total: expected_size.max(received) });
            last_cb = Instant::now();
        }
    })();
    res
}

/// Resume a push by appending the remaining local bytes from `offset` to the remote path via `cat >>`.
#[allow(clippy::too_many_arguments)]
pub fn push_append_shell<F>(
    client: &AdbClient,
    serial: &str,
    local_path: &Path,
    offset: u64,
    remote_path: &str,
    io_buf_bytes: usize,
    cancel: &AtomicBool,
    paused: &AtomicBool,
    rate_bps: f64,
    mut on_progress: F,
) -> AdbResult<u64>
where
    F: FnMut(TransferProgress),
{
    let meta = fs::metadata(local_path)?;
    let total = meta.len();
    let mut file = File::open(local_path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut reader = BufReader::with_capacity(io_buf_bytes.max(SYNC_DATA_MAX), file);

    let mut s = client.connect_transport(serial)?;
    let q = crate::adb::shell_quote(remote_path);
    send_command(&mut s, &format!("shell:cat >> {q}"))?;

    let mut buf = vec![0u8; SYNC_DATA_MAX];
    let mut sent = offset;
    let mut last_cb = Instant::now();
    let mut started = Instant::now();
    on_progress(TransferProgress { transferred: sent, total });

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = s.shutdown(std::net::Shutdown::Both);
            return Err(AdbError::Cancelled);
        }
        while paused.load(Ordering::Relaxed) {
            if cancel.load(Ordering::Relaxed) {
                let _ = s.shutdown(std::net::Shutdown::Both);
                return Err(AdbError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        s.write_all(&buf[..n])?;
        sent += n as u64;
        if rate_bps > 0.0 && !paced_wait(sent - offset, &mut started, rate_bps, cancel) {
            let _ = s.shutdown(std::net::Shutdown::Both);
            return Err(AdbError::Cancelled);
        }
        if last_cb.elapsed() >= Duration::from_millis(25) || sent == total {
            on_progress(TransferProgress { transferred: sent, total });
            last_cb = Instant::now();
        }
    }
    s.flush()?;
    let _ = s.shutdown(std::net::Shutdown::Write);
    on_progress(TransferProgress { transferred: sent, total: sent.max(total) });
    Ok(sent)
}

/// Parse `sha256sum` output and return the lowercase digest.
pub fn parse_sha256_output(out: &str) -> Option<String> {
    let tok = out.split_whitespace().next()?;
    if tok.len() == 64 && tok.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(tok.to_ascii_lowercase())
    } else {
        None
    }
}
