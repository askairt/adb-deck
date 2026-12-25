use crate::adb::protocol::{send_command, AdbClient, AdbError, AdbResult};
use crate::adb::shell_quote;
use crate::adb::sync::TransferProgress;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

struct ProgressWriter<'a, W: Write, F: FnMut(TransferProgress)> {
    inner: &'a mut W,
    sent: u64,
    total: u64,
    cancel: &'a AtomicBool,
    paused: &'a AtomicBool,
    last_cb: Instant,
    on_progress: F,
}

impl<'a, W: Write, F: FnMut(TransferProgress)> Write for ProgressWriter<'a, W, F> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        while self.paused.load(Ordering::Relaxed) {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let n = self.inner.write(buf)?;
        self.sent += n as u64;
        if self.last_cb.elapsed() >= Duration::from_millis(25) {
            (self.on_progress)(TransferProgress {
                transferred: self.sent,
                total: self.total.max(self.sent),
            });
            self.last_cb = Instant::now();
        }
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Push many small files as a single streamed tar archive into `tar -xf - -C <remote_base_dir>`.
/// Eliminates per-file SYNC roundtrip overhead for hundreds/thousands of tiny files.
pub fn push_tar_batch<F>(
    client: &AdbClient,
    serial: &str,
    items: &[(PathBuf, String)], // (local_file, relative_posix_path)
    remote_base_dir: &str,
    total_bytes: u64,
    cancel: &AtomicBool,
    paused: &AtomicBool,
    mut on_progress: F,
) -> AdbResult<u64>
where
    F: FnMut(TransferProgress),
{
    let mut s = client.connect_transport(serial)?;
    let cmd = format!(
        "exec:mkdir -p {} && tar -xf - -C {}",
        shell_quote(remote_base_dir),
        shell_quote(remote_base_dir)
    );
    send_command(&mut s, &cmd)?;

    let sent_final = {
        let mut pw = ProgressWriter {
            inner: &mut s,
            sent: 0,
            total: total_bytes,
            cancel,
            paused,
            last_cb: Instant::now(),
            on_progress: |p| on_progress(p),
        };
        let mut builder = tar::Builder::new(&mut pw);
        for (local_path, rel_posix) in items {
            if cancel.load(Ordering::Relaxed) {
                return Err(AdbError::Cancelled);
            }
            let mut file = File::open(local_path)?;
            let meta = file.metadata()?;
            let mut header = tar::Header::new_gnu();
            header.set_size(meta.len());
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, rel_posix.trim_start_matches('/'), &mut file)
                .map_err(|e| {
                    if cancel.load(Ordering::Relaxed) {
                        AdbError::Cancelled
                    } else {
                        AdbError::Io(e)
                    }
                })?;
        }
        builder.finish()?;
        drop(builder);
        pw.sent
    };

    // Signal EOF to remote `tar` while reading any stderr message.
    let _ = s.shutdown(std::net::Shutdown::Write);
    let mut err_out = Vec::new();
    let mut buf = [0u8; 2048];
    loop {
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if err_out.len() < 8192 {
                    err_out.extend_from_slice(&buf[..n]);
                }
            }
            Err(_) => break,
        }
    }
    let msg = String::from_utf8_lossy(&err_out).trim().to_string();
    if !msg.is_empty() && (msg.contains("error") || msg.contains("Error") || msg.contains("No such")) {
        return Err(AdbError::Fail(format!("tar extract error: {msg}")));
    }

    on_progress(TransferProgress {
        transferred: sent_final,
        total: sent_final.max(total_bytes),
    });
    Ok(sent_final)
}
