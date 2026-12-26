use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffAction {
    PushNew,
    PushNewer,
    PullNew,
    PullNewer,
    Same,
}

impl DiffAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::PushNew => "Push New",
            Self::PushNewer => "Push Newer",
            Self::PullNew => "Pull New",
            Self::PullNewer => "Pull Newer",
            Self::Same => "Skip Same",
        }
    }
    pub fn is_push(self) -> bool {
        matches!(self, Self::PushNew | Self::PushNewer)
    }
    pub fn is_pull(self) -> bool {
        matches!(self, Self::PullNew | Self::PullNewer)
    }
}

#[derive(Debug, Clone)]
pub struct DiffItem {
    pub name: String,
    pub action: DiffAction,
    pub local_size: Option<u64>,
    pub remote_size: Option<u64>,
    #[allow(dead_code)]
    pub local_mtime: Option<i64>,
    #[allow(dead_code)]
    pub remote_mtime: Option<i64>,
    pub local_path: String,
    pub remote_path: String,
}

/// Classify local vs remote file listings (files only) for folder sync preview.
pub fn classify_folder_diff(
    local: &[(String, u64, i64, String)],
    remote: &[(String, u64, i64, String)],
) -> Vec<DiffItem> {
    let mut out = Vec::new();
    let remote_map: std::collections::HashMap<&str, &(String, u64, i64, String)> =
        remote.iter().map(|r| (r.0.as_str(), r)).collect();
    let local_names: HashSet<&str> = local.iter().map(|l| l.0.as_str()).collect();

    for l in local {
        let (name, lsize, lmtime, lpath) = l;
        if let Some(r) = remote_map.get(name.as_str()) {
            let rsize = r.1;
            let rmtime = r.2;
            let action = if lsize == &rsize && (lmtime - rmtime).abs() <= 2 {
                DiffAction::Same
            } else if lmtime > &rmtime {
                DiffAction::PushNewer
            } else if lmtime < &rmtime {
                DiffAction::PullNewer
            } else if lsize > &rsize {
                DiffAction::PushNewer
            } else {
                DiffAction::PullNewer
            };
            out.push(DiffItem {
                name: name.clone(),
                action,
                local_size: Some(*lsize),
                remote_size: Some(rsize),
                local_mtime: Some(*lmtime),
                remote_mtime: Some(rmtime),
                local_path: lpath.clone(),
                remote_path: r.3.clone(),
            });
        } else {
            out.push(DiffItem {
                name: name.clone(),
                action: DiffAction::PushNew,
                local_size: Some(*lsize),
                remote_size: None,
                local_mtime: Some(*lmtime),
                remote_mtime: None,
                local_path: lpath.clone(),
                remote_path: String::new(),
            });
        }
    }
    for r in remote {
        if !local_names.contains(r.0.as_str()) {
            out.push(DiffItem {
                name: r.0.clone(),
                action: DiffAction::PullNew,
                local_size: None,
                remote_size: Some(r.1),
                local_mtime: None,
                remote_mtime: Some(r.2),
                local_path: String::new(),
                remote_path: r.3.clone(),
            });
        }
    }
    out.sort_by_key(|d| match d.action {
        DiffAction::PushNew => 0,
        DiffAction::PushNewer => 1,
        DiffAction::PullNew => 2,
        DiffAction::PullNewer => 3,
        DiffAction::Same => 4,
    });
    out
}

#[derive(Debug, Clone)]
pub struct BatchRenameOptions {
    pub prefix: String,
    pub suffix: String,
    pub find: String,
    pub replace: String,
    pub numbering: bool,
    pub start: u64,
    pub pad: usize,
}

impl Default for BatchRenameOptions {
    fn default() -> Self {
        Self {
            prefix: String::new(),
            suffix: String::new(),
            find: String::new(),
            replace: String::new(),
            numbering: false,
            start: 1,
            pad: 3,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BatchRenameItem {
    pub old_name: String,
    pub new_name: String,
    pub collision: bool,
}

fn split_ext(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, ext),
        _ => (name, ""),
    }
}

/// Compute batch rename results, flagging collisions between outputs or with existing names.
pub fn compute_batch_rename(names: &[String], opts: &BatchRenameOptions) -> Vec<BatchRenameItem> {
    let mut raw: Vec<(String, String)> = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let replaced = if opts.find.is_empty() {
            name.clone()
        } else {
            name.replace(&opts.find, &opts.replace)
        };
        let (stem, ext) = split_ext(&replaced);
        let mut new_stem = format!("{}{}", opts.prefix, stem);
        new_stem.push_str(&opts.suffix);
        if opts.numbering {
            let num = opts.start + i as u64;
            let pad = opts.pad.max(1);
            new_stem.push_str(&format!("_{:0width$}", num, width = pad));
        }
        let new_name = if ext.is_empty() {
            new_stem
        } else {
            format!("{new_stem}.{ext}")
        };
        raw.push((name.clone(), new_name));
    }

    let all_existing: HashSet<String> = names.iter().cloned().collect();
    let mut out_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (_, new) in &raw {
        *out_counts.entry(new.to_lowercase()).or_insert(0) += 1;
    }
    // Names that are being renamed away don't count as collisions with themselves.
    let renamed_away: HashSet<String> = raw
        .iter()
        .filter(|(old, new)| old != new)
        .map(|(old, _)| old.to_lowercase())
        .collect();

    raw.into_iter()
        .map(|(old, new)| {
            let lower = new.to_lowercase();
            let dupe_out = out_counts.get(&lower).copied().unwrap_or(0) > 1;
            let hits_existing = all_existing.contains(&new)
                && old != new
                && !renamed_away.contains(&lower);
            let empty = new.trim().is_empty();
            BatchRenameItem {
                old_name: old,
                new_name: new,
                collision: dupe_out || hits_existing || empty,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_batch_rename_preview_and_collisions() {
        let names = vec!["a.txt".to_string(), "b.txt".to_string()];
        let opts = BatchRenameOptions {
            prefix: "img_".into(),
            suffix: String::new(),
            find: "a".into(),
            replace: "x".into(),
            numbering: true,
            start: 1,
            pad: 2,
        };
        let res = compute_batch_rename(&names, &opts);
        assert_eq!(res[0].new_name, "img_x_01.txt");
        assert_eq!(res[1].new_name, "img_b_02.txt");
        assert!(res.iter().all(|r| !r.collision));

        let mut opts2 = opts.clone();
        opts2.numbering = false;
        opts2.find.clear();
        opts2.prefix.clear();
        let clash = compute_batch_rename(&["keep.txt".into(), "c.txt".into()], &opts2);
        assert!(!clash[0].collision);
        // Duplicate outputs
        let dup = compute_batch_rename(
            &["x1.txt".into(), "x2.txt".into()],
            &BatchRenameOptions {
                find: "1".into(),
                replace: "2".into(),
                ..Default::default()
            },
        );
        // x1 -> x2.txt collides with existing x2.txt unless x2 is renamed away (it is unchanged)
        assert!(dup[0].collision || dup[1].collision);
    }

    #[test]
    fn test_folder_diff_classifier() {
        let local = vec![
            ("new.txt".to_string(), 10, 100, "C:\\l\\new.txt".to_string()),
            ("same.txt".to_string(), 20, 200, "C:\\l\\same.txt".to_string()),
            ("newer_local.txt".to_string(), 30, 300, "C:\\l\\newer_local.txt".to_string()),
        ];
        let remote = vec![
            ("same.txt".to_string(), 20, 200, "/r/same.txt".to_string()),
            ("newer_local.txt".to_string(), 30, 250, "/r/newer_local.txt".to_string()),
            ("newer_remote.txt".to_string(), 40, 400, "/r/newer_remote.txt".to_string()),
        ];
        let diff = classify_folder_diff(&local, &remote);
        let by_name: std::collections::HashMap<&str, DiffAction> =
            diff.iter().map(|d| (d.name.as_str(), d.action)).collect();
        assert_eq!(by_name["new.txt"], DiffAction::PushNew);
        assert_eq!(by_name["same.txt"], DiffAction::Same);
        assert_eq!(by_name["newer_local.txt"], DiffAction::PushNewer);
        assert_eq!(by_name["newer_remote.txt"], DiffAction::PullNew);
    }
}
