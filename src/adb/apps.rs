use crate::adb::protocol::{AdbClient, AdbResult};
use crate::adb::root::RootSession;
use crate::adb::{join_remote, shell_quote};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageEntry {
    pub package: String,
    pub apk_path: String,
    pub is_system: bool,
}

/// Parse `pm list packages -f` output lines shaped like `package:/data/app/x/base.apk=com.foo`.
pub fn parse_pm_list_f(output: &str) -> Vec<PackageEntry> {
    let mut out = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("package:") else {
            continue;
        };
        let Some((path, pkg)) = rest.rsplit_once('=') else {
            continue;
        };
        if pkg.is_empty() || path.is_empty() {
            continue;
        }
        let is_system = path.starts_with("/system")
            || path.starts_with("/product")
            || path.starts_with("/vendor")
            || path.starts_with("/apex")
            || path.starts_with("/odm");
        out.push(PackageEntry {
            package: pkg.trim().to_string(),
            apk_path: path.trim().to_string(),
            is_system,
        });
    }
    out.sort_by(|a, b| a.package.to_lowercase().cmp(&b.package.to_lowercase()));
    out.dedup_by(|a, b| a.package == b.package);
    out
}

/// Parse `pm list packages -3` / `-s` output (`package:com.foo`).
pub fn parse_pm_package_names(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiskSpace {
    pub total: u64,
    pub used: u64,
    pub free: u64,
}

/// Parse `df -k <path>` output into bytes. Tolerates wrapped lines and 1K-block units.
pub fn parse_df_k(output: &str) -> Option<DiskSpace> {
    // Find the data line: last line with at least 6 whitespace-separated tokens where token 1.. are numeric.
    let mut best: Option<DiskSpace> = None;
    for line in output.lines().rev() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 6 {
            continue;
        }
        // Typical: Filesystem 1K-blocks Used Available Use% Mounted
        let (Ok(t), Ok(u), Ok(a)) = (
            cols[1].parse::<u64>(),
            cols[2].parse::<u64>(),
            cols[3].parse::<u64>(),
        ) else {
            continue;
        };
        let total = t.saturating_mul(1024);
        if total == 0 {
            continue;
        }
        best = Some(DiskSpace {
            total,
            used: u.saturating_mul(1024),
            free: a.saturating_mul(1024),
        });
        break;
    }
    if best.is_some() {
        return best;
    }
    // Wrapped form where the data line lost the filesystem column.
    for line in output.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 5 {
            if let (Ok(t), Ok(u), Ok(a)) = (
                cols[0].parse::<u64>(),
                cols[1].parse::<u64>(),
                cols[2].parse::<u64>(),
            ) {
                return Some(DiskSpace {
                    total: t.saturating_mul(1024),
                    used: u.saturating_mul(1024),
                    free: a.saturating_mul(1024),
                });
            }
        }
    }
    None
}

/// Query remote free/total space for the filesystem containing `path` via root shell.
pub fn remote_df_root(root: &RootSession, path: &str) -> AdbResult<DiskSpace> {
    let (out, _rc) = root.exec(&format!("df -k {}", shell_quote(path)), 8192)?;
    Ok(parse_df_k(&out).unwrap_or_default())
}

/// Query remote storage space via normal shell.
pub fn remote_df(client: &AdbClient, serial: &str, path: &str) -> AdbResult<DiskSpace> {
    let out = client.shell_exec(serial, &format!("df -k {}", shell_quote(path)), 8192)?;
    Ok(parse_df_k(&out).unwrap_or_default())
}

/// Local PC disk free/total bytes for the drive containing `path`.
pub fn local_disk_space(path: &std::path::Path) -> DiskSpace {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        let mut free_avail: u64 = 0;
        let mut total: u64 = 0;
        let mut total_free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_avail,
                &mut total,
                &mut total_free,
            )
        };
        if ok != 0 && total > 0 {
            return DiskSpace {
                total,
                used: total.saturating_sub(total_free),
                free: free_avail,
            };
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(out) = std::process::Command::new("df")
            .arg("-k")
            .arg(path)
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout);
                if let Some(ds) = parse_df_k(&s) {
                    return ds;
                }
            }
        }
    }
    let _ = path;
    DiskSpace::default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub enabled: bool,
    pub path: String,
}

/// Parse a Magisk/KernelSU/APatch `module.prop` key=value file.
pub fn parse_module_prop(text: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

/// List installed root modules from `/data/adb/modules` (Magisk/KernelSU/APatch compatible).
pub fn list_root_modules(root: &RootSession) -> Vec<ModuleInfo> {
    let cmd = "for d in /data/adb/modules/*/; do \
        [ -d \"$d\" ] || continue; \
        echo __MOD__:$d; \
        cat \"$d/module.prop\" 2>/dev/null; \
        [ -e \"$d/disable\" ] && echo __DISABLED__=1; \
        echo __END__; \
    done";
    let out = match root.exec(cmd, 2 * 1024 * 1024) {
        Ok((o, _)) => o,
        Err(_) => return Vec::new(),
    };
    let mut modules = Vec::new();
    let mut cur_path = String::new();
    let mut prop_text = String::new();
    let mut disabled = false;
    let flush = |path: &str, prop: &str, disabled: bool, modules: &mut Vec<ModuleInfo>| {
        if path.is_empty() {
            return;
        }
        let map = parse_module_prop(prop);
        let id = map
            .get("id")
            .cloned()
            .unwrap_or_else(|| crate::adb::file_name_remote(path.trim_end_matches('/')).to_string());
        if id.is_empty() {
            return;
        }
        modules.push(ModuleInfo {
            id,
            name: map.get("name").cloned().unwrap_or_else(|| "Unnamed module".into()),
            version: map.get("version").cloned().unwrap_or_default(),
            author: map.get("author").cloned().unwrap_or_default(),
            description: map.get("description").cloned().unwrap_or_default(),
            enabled: !disabled,
            path: path.trim_end_matches('/').to_string(),
        });
    };
    for line in out.lines() {
        if let Some(p) = line.strip_prefix("__MOD__:") {
            cur_path = p.trim().to_string();
            prop_text.clear();
            disabled = false;
        } else if line.trim() == "__END__" {
            flush(&cur_path, &prop_text, disabled, &mut modules);
            cur_path.clear();
        } else if line.trim() == "__DISABLED__=1" {
            disabled = true;
        } else {
            prop_text.push_str(line);
            prop_text.push('\n');
        }
    }
    if !cur_path.is_empty() {
        flush(&cur_path, &prop_text, disabled, &mut modules);
    }
    modules.sort_by(|a, b| a.id.cmp(&b.id));
    modules
}

/// Toggle a module's `disable` marker file. Returns the new enabled state.
pub fn set_module_disabled(root: &RootSession, module_path: &str, disabled: bool) -> AdbResult<bool> {
    let marker = join_remote(module_path, "disable");
    let q = shell_quote(&marker);
    let cmd = if disabled {
        format!("touch {q}")
    } else {
        format!("rm -f {q}")
    };
    let (out, rc) = root.exec(&cmd, 4096)?;
    if rc == 0 {
        Ok(!disabled)
    } else {
        Err(crate::adb::AdbError::Fail(format!(
            "module toggle failed (exit {rc}): {out}"
        )))
    }
}

/// Load installed packages with their APK paths and system/user classification.
#[allow(dead_code)]
pub fn load_package_entries(client: &AdbClient, serial: &str) -> AdbResult<Vec<PackageEntry>> {
    let all_out = client.shell_exec(serial, "pm list packages -f", 4 * 1024 * 1024)?;
    let sys_out = client.shell_exec(serial, "pm list packages -s", 2 * 1024 * 1024)?;
    let sys_names: std::collections::HashSet<String> =
        parse_pm_package_names(&sys_out).into_iter().collect();
    let mut pkgs = parse_pm_list_f(&all_out);
    for p in &mut pkgs {
        if sys_names.contains(&p.package) {
            p.is_system = true;
        }
    }
    Ok(pkgs)
}
