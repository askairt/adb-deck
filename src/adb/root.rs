use crate::adb::protocol::{send_command, AdbClient, AdbError, AdbResult};
use crate::adb::sync::{RemoteEntry, SyncClient, TransferProgress};
use crate::adb::{file_name_remote, join_remote, shell_quote};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootKind {
    None,
    AdbdRoot,
    Magisk,
    KernelSU,
    APatch,
    SuperSU,
    GenericSu,
}

impl RootKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "No Root",
            Self::AdbdRoot => "adbd root",
            Self::Magisk => "Magisk",
            Self::KernelSU => "KernelSU",
            Self::APatch => "APatch",
            Self::SuperSU => "SuperSU",
            Self::GenericSu => "su",
        }
    }

    pub fn is_rooted(&self) -> bool {
        !matches!(self, Self::None)
    }
}

#[derive(Debug, Clone)]
pub struct RootInfo {
    pub kind: RootKind,
    pub version: Option<String>,
    pub su_path: Option<String>,
    pub adbd_is_root: bool,
    pub selinux: String,
    pub android_version: String,
    pub sdk_int: String,
    pub abi: String,
    pub model: String,
    pub has_busybox: bool,
    pub has_toybox: bool,
    pub has_tar: bool,
    pub has_sha256sum: bool,
}

impl Default for RootInfo {
    fn default() -> Self {
        Self {
            kind: RootKind::None,
            version: None,
            su_path: None,
            adbd_is_root: false,
            selinux: "unknown".into(),
            android_version: "unknown".into(),
            sdk_int: "unknown".into(),
            abi: "unknown".into(),
            model: "unknown".into(),
            has_busybox: false,
            has_toybox: false,
            has_tar: false,
            has_sha256sum: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MountEntry {
    pub device: String,
    pub mount_point: String,
    pub fs_type: String,
    pub read_write: bool,
    pub options: String,
}

/// Probe device root capabilities, SELinux mode, Android version, and available CLI tools.
pub fn probe_root(client: &AdbClient, serial: &str) -> AdbResult<RootInfo> {
    let script = concat!(
        "echo __ID__=$(id -u);",
        "echo __SU__=$(command -v su 2>/dev/null || true);",
        "echo __SUV__=$(su -v 2>/dev/null || su --version 2>/dev/null || true);",
        "echo __SEL__=$(getenforce 2>/dev/null || echo unknown);",
        "echo __VER__=$(getprop ro.build.version.release);",
        "echo __SDK__=$(getprop ro.build.version.sdk);",
        "echo __ABI__=$(getprop ro.product.cpu.abi);",
        "echo __MOD__=$(getprop ro.product.model);",
        "echo __BB__=$(command -v busybox 2>/dev/null || true);",
        "echo __TB__=$(command -v toybox 2>/dev/null || true);",
        "echo __TAR__=$(command -v tar 2>/dev/null || true);",
        "echo __SHA__=$(command -v sha256sum 2>/dev/null || true);",
        "echo __KSU__=$( [ -e /data/adb/ksud ] && echo 1 || echo 0 );",
        "echo __APD__=$( [ -e /data/adb/apd ] && echo 1 || echo 0 );",
        "echo __MAG__=$( [ -e /sbin/magisk ] || command -v magisk 2>/dev/null || true );"
    );

    let out = client.shell_exec(serial, script, 16 * 1024)?;
    let mut info = RootInfo::default();
    let mut su_ver = String::new();
    let mut has_ksu = false;
    let mut has_ap = false;
    let mut has_mag = false;

    for line in out.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("__ID__=") {
            info.adbd_is_root = v.trim() == "0";
        } else if let Some(v) = line.strip_prefix("__SU__=") {
            let v = v.trim();
            if !v.is_empty() {
                info.su_path = Some(v.to_string());
            }
        } else if let Some(v) = line.strip_prefix("__SUV__=") {
            su_ver = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("__SEL__=") {
            info.selinux = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("__VER__=") {
            info.android_version = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("__SDK__=") {
            info.sdk_int = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("__ABI__=") {
            info.abi = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("__MOD__=") {
            info.model = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("__BB__=") {
            info.has_busybox = !v.trim().is_empty();
        } else if let Some(v) = line.strip_prefix("__TB__=") {
            info.has_toybox = !v.trim().is_empty();
        } else if let Some(v) = line.strip_prefix("__TAR__=") {
            info.has_tar = !v.trim().is_empty();
        } else if let Some(v) = line.strip_prefix("__SHA__=") {
            info.has_sha256sum = !v.trim().is_empty();
        } else if let Some(v) = line.strip_prefix("__KSU__=") {
            has_ksu = v.trim() == "1";
        } else if let Some(v) = line.strip_prefix("__APD__=") {
            has_ap = v.trim() == "1";
        } else if let Some(v) = line.strip_prefix("__MAG__=") {
            has_mag = !v.trim().is_empty();
        }
    }

    let lv = su_ver.to_lowercase();
    info.kind = if info.adbd_is_root {
        RootKind::AdbdRoot
    } else if has_ap || lv.contains("apatch") {
        RootKind::APatch
    } else if has_ksu || lv.contains("kernelsu") {
        RootKind::KernelSU
    } else if has_mag || lv.contains("magisk") {
        RootKind::Magisk
    } else if lv.contains("supersu") {
        RootKind::SuperSU
    } else if info.su_path.is_some() {
        RootKind::GenericSu
    } else {
        RootKind::None
    };

    if !su_ver.is_empty() {
        info.version = Some(su_ver);
    }
    Ok(info)
}

/// Persistent framed `su` session so root file operations don't spawn `su` per file.
pub struct RootSession {
    serial: String,
    use_su: bool,
    stream: Mutex<Option<TcpStream>>,
    client: AdbClient,
}

impl RootSession {
    pub fn new(client: AdbClient, serial: String, adbd_is_root: bool) -> Self {
        Self {
            serial,
            use_su: !adbd_is_root,
            stream: Mutex::new(None),
            client,
        }
    }

    fn ensure_connected<'a>(
        client: &AdbClient,
        serial: &str,
        use_su: bool,
        slot: &'a mut Option<TcpStream>,
    ) -> AdbResult<&'a mut TcpStream> {
        if slot.is_none() {
            let mut s = client.connect_transport(serial)?;
            let cmd = if use_su { "shell:su" } else { "shell:" };
            send_command(&mut s, cmd)?;
            s.set_read_timeout(Some(Duration::from_secs(20)))?;
            s.set_write_timeout(Some(Duration::from_secs(20)))?;
            *slot = Some(s);
        }
        Ok(slot.as_mut().unwrap())
    }

    /// Execute a command inside the persistent root shell, returning `(stdout, exit_code)`.
    pub fn exec(&self, command: &str, max_bytes: usize) -> AdbResult<(String, i32)> {
        let mut guard = self.stream.lock().unwrap();
        let res = (|| -> AdbResult<(String, i32)> {
            let s = Self::ensure_connected(&self.client, &self.serial, self.use_su, &mut guard)?;
            let token = Uuid::new_v4().simple().to_string();
            let start_marker = format!("__ADBDECK_S_{token}__");
            let end_marker = format!("__ADBDECK_E_{token}__");
            let wrapped = format!(
                "echo {start_marker}; {{ {command}; }} 2>&1; __rc=$?; printf '\\n{end_marker}:%d\\n' \"$__rc\"\n"
            );
            s.write_all(wrapped.as_bytes())?;
            s.flush()?;

            let mut acc = Vec::with_capacity(4096);
            let mut buf = [0u8; 8192];
            let end_bytes = format!("{end_marker}:");

            loop {
                let n = s.read(&mut buf)?;
                if n == 0 {
                    return Err(AdbError::Protocol("Root shell closed unexpectedly".into()));
                }
                if acc.len() < max_bytes {
                    let take = n.min(max_bytes - acc.len());
                    acc.extend_from_slice(&buf[..take]);
                } else {
                    // Still track trailing window for end marker so framing stays synced.
                    let keep = end_bytes.len() + 32;
                    if acc.len() > keep {
                        let start = acc.len() - keep;
                        acc.drain(0..start);
                    }
                    acc.extend_from_slice(&buf[..n]);
                }

                let text = String::from_utf8_lossy(&acc);
                if let Some(pos) = text.rfind(&end_bytes) {
                    let after = &text[pos + end_bytes.len()..];
                    if let Some(nl) = after.find('\n') {
                        let code_str = after[..nl].trim();
                        let exit_code = code_str.parse::<i32>().unwrap_or(-1);
                        let body = extract_between_markers(&text[..pos], &start_marker);
                        return Ok((body, exit_code));
                    }
                }
            }
        })();

        if res.is_err() {
            // Reset broken session so next command reconnects cleanly.
            *guard = None;
        }
        res
    }

    #[allow(dead_code)]
    pub fn close(&self) {
        let mut guard = self.stream.lock().unwrap();
        if let Some(mut s) = guard.take() {
            let _ = s.write_all(b"exit\n");
            let _ = s.flush();
        }
    }
}

pub fn extract_between_markers(raw: &str, start_marker: &str) -> String {
    let body = if let Some(idx) = raw.find(start_marker) {
        let after = &raw[idx + start_marker.len()..];
        after.strip_prefix("\r\n").or_else(|| after.strip_prefix('\n')).unwrap_or(after)
    } else {
        raw
    };
    body.trim_end_matches(&['\r', '\n'][..]).to_string()
}

/// Parse `/proc/mounts` into structured `MountEntry` records.
pub fn parse_mounts(proc_mounts: &str) -> Vec<MountEntry> {
    let mut out = Vec::new();
    for line in proc_mounts.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(dev) = parts.next() else { continue };
        let Some(mp) = parts.next() else { continue };
        let Some(fs_type) = parts.next() else { continue };
        let Some(opts) = parts.next() else { continue };
        let rw = opts.split(',').any(|o| o == "rw");
        out.push(MountEntry {
            device: dev.to_string(),
            mount_point: mp.to_string(),
            fs_type: fs_type.to_string(),
            read_write: rw,
            options: opts.to_string(),
        });
    }
    out
}

pub fn list_mounts(client: &AdbClient, serial: &str) -> AdbResult<Vec<MountEntry>> {
    let raw = client.shell_exec(serial, "cat /proc/mounts", 256 * 1024)?;
    Ok(parse_mounts(&raw))
}

pub fn remount_partition(
    root: &RootSession,
    mount_point: &str,
    rw: bool,
) -> AdbResult<String> {
    let mode = if rw { "rw" } else { "ro" };
    let q = shell_quote(mount_point);
    let cmd = format!("mount -o remount,{mode} {q}");
    let (out, rc) = root.exec(&cmd, 16 * 1024)?;
    if rc == 0 {
        Ok(format!("Remounted {mount_point} as {mode}"))
    } else {
        let hint = if rw && (out.contains("Read-only") || out.contains("Permission denied") || out.is_empty()) {
            " (Device may use dm-verity, AVB, or dynamic read-only EROFS/super partitions; try `adb disable-verity` or a Magisk/KernelSU overlay module.)"
        } else {
            ""
        };
        Err(AdbError::Fail(format!(
            "remount failed (exit {rc}): {out}{hint}"
        )))
    }
}

pub fn set_selinux_enforcing(root: &RootSession, enforcing: bool) -> AdbResult<String> {
    let val = if enforcing { "1" } else { "0" };
    let (out, rc) = root.exec(&format!("setenforce {val} && getenforce"), 4096)?;
    if rc == 0 {
        Ok(out.trim().to_string())
    } else {
        Err(AdbError::Fail(format!("setenforce failed (exit {rc}): {out}")))
    }
}

pub fn chmod_path(root: &RootSession, path: &str, octal: &str, recursive: bool) -> AdbResult<()> {
    let flag = if recursive { "-R " } else { "" };
    let cmd = format!("chmod {flag}{octal} {}", shell_quote(path));
    let (out, rc) = root.exec(&cmd, 8192)?;
    if rc == 0 {
        Ok(())
    } else {
        Err(AdbError::Fail(format!("chmod failed (exit {rc}): {out}")))
    }
}

pub fn chown_path(root: &RootSession, path: &str, owner: &str, recursive: bool) -> AdbResult<()> {
    let flag = if recursive { "-R " } else { "" };
    let cmd = format!("chown {flag}{} {}", shell_quote(owner), shell_quote(path));
    let (out, rc) = root.exec(&cmd, 8192)?;
    if rc == 0 {
        Ok(())
    } else {
        Err(AdbError::Fail(format!("chown failed (exit {rc}): {out}")))
    }
}

pub fn restorecon_path(root: &RootSession, path: &str, recursive: bool) -> AdbResult<String> {
    let flag = if recursive { "-R " } else { "" };
    let cmd = format!("restorecon {flag}{}", shell_quote(path));
    let (out, rc) = root.exec(&cmd, 8192)?;
    if rc == 0 {
        Ok(out)
    } else {
        Err(AdbError::Fail(format!("restorecon failed (exit {rc}): {out}")))
    }
}

/// List a directory via root shell (`stat` formatted records, fallback to `ls -la`).
pub fn list_dir_root(root: &RootSession, dir: &str) -> AdbResult<Vec<RemoteEntry>> {
    let q = shell_quote(dir);
    // Use tab-separated toybox/busybox stat; trailing `/*` and `/.*` handles dotfiles cleanly.
    let cmd = format!(
        "for f in {q}/* {q}/.*; do [ -e \"$f\" ] || [ -L \"$f\" ] || continue; \
         b=${{f##*/}}; [ \"$b\" = \".\" ] || [ \"$b\" = \"..\" ] && continue; \
         stat -c '%f\t%s\t%Y\t%u\t%g\t%U\t%G\t%N' \"$f\" 2>/dev/null || ls -ldn \"$f\" 2>/dev/null; done"
    );
    let (out, rc) = root.exec(&cmd, 16 * 1024 * 1024)?;
    if rc != 0 && out.trim().is_empty() {
        return Err(AdbError::Fail(format!("Cannot list {dir} (exit {rc})")));
    }

    let mut entries = Vec::new();
    for line in out.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        if let Some(entry) = parse_stat_line(dir, line) {
            entries.push(entry);
        }
    }
    Ok(entries)
}

fn parse_stat_line(dir: &str, line: &str) -> Option<RemoteEntry> {
    let cols: Vec<&str> = line.splitn(8, '\t').collect();
    if cols.len() == 8 {
        let mode = u32::from_str_radix(cols[0].trim(), 16).ok()?;
        let size = cols[1].trim().parse::<u64>().unwrap_or(0);
        let mtime = cols[2].trim().parse::<i64>().unwrap_or(0);
        let uid = cols[3].trim().parse::<u32>().unwrap_or(0);
        let gid = cols[4].trim().parse::<u32>().unwrap_or(0);
        let owner_name = Some(cols[5].trim().to_string()).filter(|s| !s.is_empty());
        let group_name = Some(cols[6].trim().to_string()).filter(|s| !s.is_empty());
        let raw_name = cols[7].trim();
        let (path, symlink_target) = parse_stat_name_and_target(raw_name);
        let name = file_name_remote(&path).to_string();
        if name == "." || name == ".." {
            return None;
        }
        let ftype = mode & 0o170000;
        let is_symlink = ftype == 0o120000;
        let is_dir = ftype == 0o040000;
        return Some(RemoteEntry {
            name,
            path: join_remote(dir, file_name_remote(&path)),
            mode,
            size,
            mtime,
            uid,
            gid,
            is_dir,
            is_symlink,
            symlink_target,
            owner_name,
            group_name,
        });
    }
    None
}

fn parse_stat_name_and_target(raw: &str) -> (String, Option<String>) {
    // Handles both `'/foo/bar' -> '/baz'` and `/foo/bar -> /baz`.
    let cleaned = raw.trim();
    if let Some((left, right)) = cleaned.split_once(" -> ") {
        let l = unquote_stat(left);
        let r = unquote_stat(right);
        (l, Some(r))
    } else {
        (unquote_stat(cleaned), None)
    }
}

fn unquote_stat(s: &str) -> String {
    let t = s.trim();
    if (t.starts_with('\'') && t.ends_with('\'')) || (t.starts_with('`') && t.ends_with('\'')) {
        t[1..t.len().saturating_sub(1)].to_string()
    } else {
        t.to_string()
    }
}

/// Root-safe streamed push: stage via fast ADB SYNC into `/data/local/tmp/.adbdeck_<uuid>`,
/// then move/copy via `su` and restore permissions, owner, and SELinux context. Always cleans up.
pub fn root_push_staged<F>(
    client: &AdbClient,
    serial: &str,
    root: &RootSession,
    local_path: &Path,
    remote_dest: &str,
    io_buf_bytes: usize,
    cancel: &AtomicBool,
    paused: &AtomicBool,
    on_progress: F,
) -> AdbResult<u64>
where
    F: FnMut(TransferProgress),
{
    let stage = format!("/data/local/tmp/.adbdeck_{}", Uuid::new_v4().simple());
    let mut sync = SyncClient::connect(client, serial)?;
    let bytes = sync.push_file(
        local_path,
        &stage,
        0o100644,
        io_buf_bytes,
        cancel,
        paused,
        on_progress,
    )?;
    sync.quit();

    let stage_q = shell_quote(&stage);
    let dest_q = shell_quote(remote_dest);
    // Preserve destination perms if overwriting an existing file; otherwise 0644.
    let cmd = format!(
        "if [ -e {dest_q} ]; then \
           cp -p {dest_q} {dest_q}.adbdeck_meta 2>/dev/null || true; \
           cp -f {stage_q} {dest_q} && rm -f {stage_q} && rm -f {dest_q}.adbdeck_meta; \
         else \
           cp -f {stage_q} {dest_q} && chmod 0644 {dest_q} && rm -f {stage_q}; \
         fi && restorecon {dest_q} 2>/dev/null || true"
    );
    let (out, rc) = root.exec(&cmd, 8192)?;
    if rc != 0 {
        let _ = root.exec(&format!("rm -f {stage_q}"), 1024);
        return Err(AdbError::Fail(format!(
            "Root commit to {remote_dest} failed (exit {rc}): {out}"
        )));
    }
    Ok(bytes)
}

/// Root-safe streamed pull via `su -c 'cat <path>'` (or `cat <path>` if adbd is root).
pub fn root_pull_stream<F>(
    client: &AdbClient,
    serial: &str,
    adbd_is_root: bool,
    remote_path: &str,
    local_path: &Path,
    expected_size: u64,
    io_buf_bytes: usize,
    cancel: &AtomicBool,
    paused: &AtomicBool,
    mut on_progress: F,
) -> AdbResult<u64>
where
    F: FnMut(TransferProgress),
{
    if let Some(parent) = local_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut s = client.connect_transport(serial)?;
    let q = shell_quote(remote_path);
    let cmd = if adbd_is_root {
        format!("exec:cat {q}")
    } else {
        format!("exec:su -c {}", shell_quote(&format!("cat {q}")))
    };
    send_command(&mut s, &cmd)?;

    let file = File::create(local_path)?;
    let mut writer = BufWriter::with_capacity(io_buf_bytes.max(65_536), file);
    let mut buf = vec![0u8; 65_536];
    let mut received = 0u64;
    let mut last_cb = Instant::now();

    on_progress(TransferProgress {
        transferred: 0,
        total: expected_size,
    });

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
            on_progress(TransferProgress {
                transferred: received,
                total: expected_size.max(received),
            });
            return Ok(received);
        }
        writer.write_all(&buf[..n])?;
        received += n as u64;
        if last_cb.elapsed() >= Duration::from_millis(25) {
            on_progress(TransferProgress {
                transferred: received,
                total: expected_size.max(received),
            });
            last_cb = Instant::now();
        }
    })();

    if res.is_err() {
        drop(writer);
        let _ = std::fs::remove_file(local_path);
    }
    res
}

/// Stream-read a small remote text file into memory (capped at `max_bytes`).
pub fn read_remote_text(
    client: &AdbClient,
    serial: &str,
    root: Option<&RootSession>,
    remote_path: &str,
    max_bytes: usize,
) -> AdbResult<String> {
    let q = shell_quote(remote_path);
    let cmd = format!("head -c {} {q}", max_bytes);
    if let Some(r) = root {
        let (out, rc) = r.exec(&cmd, max_bytes + 4096)?;
        if rc != 0 {
            return Err(AdbError::Fail(format!("Read failed (exit {rc}): {out}")));
        }
        Ok(out)
    } else {
        client.shell_exec(serial, &cmd, max_bytes + 4096)
    }
}

/// Write a small UTF-8 text file safely to Android (via temp file + SYNC, or root stage).
pub fn write_remote_text(
    client: &AdbClient,
    serial: &str,
    root: Option<&RootSession>,
    remote_path: &str,
    content: &str,
) -> AdbResult<()> {
    let tmp = std::env::temp_dir().join(format!("adbdeck_edit_{}.tmp", Uuid::new_v4().simple()));
    std::fs::write(&tmp, content.as_bytes())?;
    let cancel = AtomicBool::new(false);
    let paused = AtomicBool::new(false);
    let res = if let Some(r) = root {
        root_push_staged(client, serial, r, &tmp, remote_path, 65_536, &cancel, &paused, |_| {})
            .map(|_| ())
    } else {
        let mut sync = SyncClient::connect(client, serial)?;
        let r = sync
            .push_file(&tmp, remote_path, 0o100644, 65_536, &cancel, &paused, |_| {})
            .map(|_| ());
        sync.quit();
        r
    };
    let _ = std::fs::remove_file(&tmp);
    res
}

/// Compute local file SHA-256 in streaming constant memory.
pub fn local_sha256(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}
