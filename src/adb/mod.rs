pub mod apps;
pub mod protocol;
pub mod root;
pub mod shell;
pub mod sync;
pub mod tar_stream;
pub mod tracker;

#[cfg(test)]
mod tests;

pub use protocol::{AdbClient, AdbError};
pub use sync::RemoteEntry;
#[cfg(test)]
pub use sync::SyncClient;
pub use tracker::{find_adb_executable, run_adb_cli, start_adb_server};

/// Join two POSIX remote paths cleanly without double slashes.
pub fn join_remote(base: &str, name: &str) -> String {
    if name.starts_with('/') {
        return normalize_remote(name);
    }
    let b = base.trim_end_matches('/');
    if b.is_empty() {
        format!("/{}", name.trim_start_matches('/'))
    } else {
        format!("{}/{}", b, name.trim_start_matches('/'))
    }
}

/// Normalize a POSIX path (remove redundant slashes, trailing slash except root).
pub fn normalize_remote(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    if parts.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", parts.join("/"))
    }
}

pub fn parent_remote(path: &str) -> String {
    let norm = normalize_remote(path);
    if norm == "/" {
        return "/".to_string();
    }
    match norm.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(idx) => norm[..idx].to_string(),
    }
}

pub fn file_name_remote(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/";
    }
    match trimmed.rfind('/') {
        Some(idx) => &trimmed[idx + 1..],
        None => trimmed,
    }
}

/// Escape a string for safe use as a single POSIX sh argument.
pub fn shell_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if b < MIB {
        format!("{:.1} KiB", b / KIB)
    } else if b < GIB {
        format!("{:.2} MiB", b / MIB)
    } else if b < TIB {
        format!("{:.2} GiB", b / GIB)
    } else {
        format!("{:.2} TiB", b / TIB)
    }
}

pub fn format_mode(mode: u32) -> String {
    let file_type = match mode & 0o170000 {
        0o040000 => 'd',
        0o120000 => 'l',
        0o020000 => 'c',
        0o060000 => 'b',
        0o010000 => 'p',
        0o140000 => 's',
        _ => '-',
    };
    let flags = [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ];
    let mut s = String::with_capacity(10);
    s.push(file_type);
    for (i, (bit, ch)) in flags.iter().enumerate() {
        let on = (mode & bit) != 0;
        let out = match (i, on) {
            (2, true) if (mode & 0o4000) != 0 => 's',
            (2, false) if (mode & 0o4000) != 0 => 'S',
            (5, true) if (mode & 0o2000) != 0 => 's',
            (5, false) if (mode & 0o2000) != 0 => 'S',
            (8, true) if (mode & 0o1000) != 0 => 't',
            (8, false) if (mode & 0o1000) != 0 => 'T',
            (_, true) => *ch,
            (_, false) => '-',
        };
        s.push(out);
    }
    s
}

pub fn format_duration(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "--".to_string();
    }
    let total = secs.round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{}h {:02}m {:02}s", h, m, s)
    } else if m > 0 {
        format!("{}m {:02}s", m, s)
    } else {
        format!("{}s", s)
    }
}
