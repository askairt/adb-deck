use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;
use thiserror::Error;

pub type AdbResult<T> = Result<T, AdbError>;

#[derive(Debug, Error)]
pub enum AdbError {
    #[error("ADB protocol error: {0}")]
    Protocol(String),
    #[error("ADB server returned failure: {0}")]
    Fail(String),
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    #[error("Operation cancelled")]
    Cancelled,
    #[error("Invalid UTF-8 in ADB response")]
    InvalidUtf8,
}

#[derive(Debug, Clone)]
pub struct AdbClient {
    pub addr: String,
    pub timeout: Duration,
}

impl AdbClient {
    pub fn new(addr: impl Into<String>, timeout_secs: u64) -> Self {
        Self {
            addr: addr.into(),
            timeout: Duration::from_secs(timeout_secs.max(5)),
        }
    }

    pub fn connect(&self) -> AdbResult<TcpStream> {
        let mut addrs = self.addr.to_socket_addrs()?;
        let sock_addr = addrs
            .next()
            .ok_or_else(|| AdbError::Protocol(format!("Cannot resolve {}", self.addr)))?;
        let stream = TcpStream::connect_timeout(&sock_addr, Duration::from_secs(5))?;
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(Some(self.timeout))?;
        stream.set_write_timeout(Some(self.timeout))?;
        Ok(stream)
    }

    pub fn connect_no_timeout(&self) -> AdbResult<TcpStream> {
        let mut addrs = self.addr.to_socket_addrs()?;
        let sock_addr = addrs
            .next()
            .ok_or_else(|| AdbError::Protocol(format!("Cannot resolve {}", self.addr)))?;
        let stream = TcpStream::connect_timeout(&sock_addr, Duration::from_secs(5))?;
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(None)?;
        stream.set_write_timeout(Some(self.timeout))?;
        Ok(stream)
    }

    #[allow(dead_code)]
    pub fn server_version(&self) -> AdbResult<u32> {
        let mut s = self.connect()?;
        send_command(&mut s, "host:version")?;
        let payload = read_hex_prefixed(&mut s)?;
        u32::from_str_radix(payload.trim(), 16)
            .map_err(|_| AdbError::Protocol(format!("Invalid version payload: {payload}")))
    }

    pub fn host_features(&self, serial: &str) -> AdbResult<HashSet<String>> {
        let mut s = self.connect_transport(serial)?;
        send_command(&mut s, "host:features")?;
        let payload = read_hex_prefixed(&mut s)?;
        Ok(payload
            .split(',')
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty())
            .collect())
    }

    /// Connect and switch socket to a specific device transport.
    pub fn connect_transport(&self, serial: &str) -> AdbResult<TcpStream> {
        let mut s = self.connect()?;
        let cmd = format!("host:transport:{serial}");
        send_command(&mut s, &cmd)?;
        Ok(s)
    }

    /// Connect a transport socket with no read timeout (for streaming shell/logcat/tracker).
    pub fn connect_transport_streaming(&self, serial: &str) -> AdbResult<TcpStream> {
        let mut s = self.connect_no_timeout()?;
        let cmd = format!("host:transport:{serial}");
        send_command(&mut s, &cmd)?;
        Ok(s)
    }

    /// Open a one-shot shell command and read all stdout/stderr into a UTF-8 string (bounded).
    pub fn shell_exec(&self, serial: &str, command: &str, max_bytes: usize) -> AdbResult<String> {
        let mut s = self.connect_transport(serial)?;
        let cmd = format!("shell:{command}");
        send_command(&mut s, &cmd)?;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            match s.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    let take = n.min(max_bytes.saturating_sub(buf.len()));
                    buf.extend_from_slice(&chunk[..take]);
                    if buf.len() >= max_bytes {
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(String::from_utf8_lossy(&buf).into_owned())
    }

    /// Open a `sync:` service connection to the device.
    pub fn open_sync(&self, serial: &str) -> AdbResult<TcpStream> {
        let mut s = self.connect_transport(serial)?;
        send_command(&mut s, "sync:")?;
        Ok(s)
    }

    /// Ask adbd on the device to restart as root (`root:`) or unroot (`unroot:`).
    pub fn set_adbd_root(&self, serial: &str, enable: bool) -> AdbResult<String> {
        let mut s = self.connect_transport(serial)?;
        let cmd = if enable { "root:" } else { "unroot:" };
        send_command(&mut s, cmd)?;
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        Ok(out.trim().to_string())
    }

    /// Reboot device into system, recovery, bootloader, or fastbootd.
    pub fn reboot(&self, serial: &str, target: &str) -> AdbResult<()> {
        let mut s = self.connect_transport(serial)?;
        let cmd = format!("reboot:{target}");
        send_command(&mut s, &cmd)?;
        Ok(())
    }

    /// Connect to a remote ADB-over-TCP endpoint (`host:connect:<addr>`).
    pub fn host_connect(&self, target: &str) -> AdbResult<String> {
        let mut s = self.connect()?;
        send_command(&mut s, &format!("host:connect:{target}"))?;
        read_hex_prefixed(&mut s)
    }

    /// Disconnect a remote ADB-over-TCP endpoint (`host:disconnect:<addr>`).
    pub fn host_disconnect(&self, target: &str) -> AdbResult<String> {
        let mut s = self.connect()?;
        send_command(&mut s, &format!("host:disconnect:{target}"))?;
        read_hex_prefixed(&mut s)
    }

    /// List currently connected devices once (fallback if tracker isn't running).
    #[allow(dead_code)]
    pub fn list_devices(&self) -> AdbResult<Vec<String>> {
        let mut s = self.connect()?;
        send_command(&mut s, "host:devices-l")?;
        let payload = read_hex_prefixed(&mut s)?;
        Ok(payload.lines().map(|l| l.to_string()).collect())
    }
}

/// Write `<4-hex-len><cmd>` and validate the `OKAY` / `FAIL` response header.
pub fn send_command<W: Write + Read>(stream: &mut W, cmd: &str) -> AdbResult<()> {
    let bytes = cmd.as_bytes();
    if bytes.len() > 0xFFFF {
        return Err(AdbError::Protocol("ADB command exceeds 65535 bytes".into()));
    }
    let header = format!("{:04x}", bytes.len());
    stream.write_all(header.as_bytes())?;
    stream.write_all(bytes)?;
    stream.flush()?;
    read_status(stream)
}

pub fn read_status<R: Read>(stream: &mut R) -> AdbResult<()> {
    let mut status = [0u8; 4];
    stream.read_exact(&mut status)?;
    match &status {
        b"OKAY" => Ok(()),
        b"FAIL" => {
            let msg = read_hex_prefixed(stream).unwrap_or_else(|_| "Unknown ADB failure".into());
            Err(AdbError::Fail(msg))
        }
        other => Err(AdbError::Protocol(format!(
            "Unexpected status header: {:?}",
            String::from_utf8_lossy(other)
        ))),
    }
}

pub fn read_hex_prefixed<R: Read>(stream: &mut R) -> AdbResult<String> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf)?;
    let len_str = std::str::from_utf8(&len_buf)
        .map_err(|_| AdbError::Protocol("Non-UTF8 hex length prefix".into()))?;
    let len = usize::from_str_radix(len_str, 16)
        .map_err(|_| AdbError::Protocol(format!("Invalid hex length prefix: {len_str}")))?;
    let mut payload = vec![0u8; len];
    if len > 0 {
        stream.read_exact(&mut payload)?;
    }
    String::from_utf8(payload).map_err(|_| AdbError::InvalidUtf8)
}

pub fn read_u32_le_prefixed_string<R: Read>(stream: &mut R, len: u32) -> AdbResult<String> {
    let capped = (len as usize).min(1024 * 1024);
    let mut buf = vec![0u8; capped];
    if capped > 0 {
        stream.read_exact(&mut buf)?;
    }
    if len as usize > capped {
        let mut discard = [0u8; 1024];
        let mut rem = len as usize - capped;
        while rem > 0 {
            let n = stream.read(&mut discard[..rem.min(1024)])?;
            if n == 0 {
                break;
            }
            rem -= n;
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}
