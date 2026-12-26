use crate::adb::root::{local_sha256, root_pull_stream, root_push_staged, RootSession};
use crate::adb::sync::{
    parse_sha256_output, pull_resume_shell, push_append_shell, SyncClient, TransferProgress,
};
use crate::adb::tar_stream::push_tar_batch;
use crate::adb::{file_name_remote, join_remote, AdbClient, AdbError};
use crate::config::ConflictPolicy;
use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    Push,
    Pull,
}

impl TransferDirection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Push => "Push",
            Self::Pull => "Pull",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyState {
    NotRequested,
    Verified,
    Mismatch(String),
}

impl VerifyState {
    pub fn badge(&self) -> Option<&'static str> {
        match self {
            Self::NotRequested => None,
            Self::Verified => Some("VERIFIED"),
            Self::Mismatch(_) => Some("MISMATCH"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferStatus {
    Queued,
    Streaming,
    Done,
    Skipped,
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct TransferItem {
    pub id: u64,
    pub serial: String,
    pub direction: TransferDirection,
    pub source: String,
    pub dest: String,
    pub use_root: bool,
    pub adbd_is_root: bool,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub status: TransferStatus,
    pub speed_bps: f64,
    pub verify: VerifyState,
    pub resumed_from: Option<u64>,
    #[allow(dead_code)]
    pub retries: u32,
}

#[derive(Debug, Clone)]
pub struct ConflictPrompt {
    #[allow(dead_code)]
    pub id: u64,
    #[allow(dead_code)]
    pub item_id: u64,
    pub file_name: String,
    #[allow(dead_code)]
    pub direction: TransferDirection,
    pub src_size: u64,
    pub dst_size: u64,
    pub dst_path: String,
    pub reply: Sender<ConflictDecision>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictDecision {
    Overwrite,
    OverwriteAll,
    Skip,
    SkipAll,
    AutoRename,
    Resume,
    CancelAll,
}

#[derive(Debug, Clone)]
pub struct QueueSnapshot {
    pub items: Vec<TransferItem>,
    pub total_files: usize,
    pub done_files: usize,
    pub failed_files: usize,
    pub active_files: usize,
    pub scanning: bool,
    pub paused: bool,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub aggregate_speed_bps: f64,
    pub eta_secs: Option<f64>,
    pub speed_history: Vec<f32>,
    pub pending_conflict: Option<ConflictPrompt>,
}

#[derive(Debug, Clone)]
pub struct EnqueueRequest {
    pub serial: String,
    pub direction: TransferDirection,
    pub sources: Vec<String>,
    pub dest_dir: String,
    pub use_root: bool,
    pub adbd_is_root: bool,
    pub use_v2_sync: bool,
    pub conflict_policy: ConflictPolicy,
    pub io_buffer_kib: usize,
    pub concurrency: usize,
    pub tar_turbo_enabled: bool,
    pub tar_turbo_min_files: usize,
    pub tar_turbo_max_avg_kib: u64,
    pub auto_verify_sha256: bool,
    pub bandwidth_limit_mibs: f64,
}

struct ActiveJob {
    cancel: Arc<AtomicBool>,
}

struct SharedState {
    items: Vec<TransferItem>,
    index_by_id: HashMap<u64, usize>,
    pending_ids: VecDeque<u64>,
    active_jobs: HashMap<u64, ActiveJob>,
    scanning: bool,
    conflict_override: Option<ConflictDecision>,
    pending_conflict: Option<ConflictPrompt>,
    next_id: u64,
    max_history: usize,
    // Throughput tracking
    ewma_bps: f64,
    last_sample_at: Instant,
    last_sample_bytes: u64,
    speed_history: VecDeque<f32>, // KiB/s or MiB/s? Store MB/s (bytes / 1e6)
    total_bytes_hint: u64,
    completed_bytes: u64,
}

impl SharedState {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            index_by_id: HashMap::new(),
            pending_ids: VecDeque::new(),
            active_jobs: HashMap::new(),
            scanning: false,
            conflict_override: None,
            pending_conflict: None,
            next_id: 1,
            max_history: 20_000,
            ewma_bps: 0.0,
            last_sample_at: Instant::now(),
            last_sample_bytes: 0,
            speed_history: VecDeque::with_capacity(60),
            total_bytes_hint: 0,
            completed_bytes: 0,
        }
    }

    fn push_item(&mut self, mut item: TransferItem) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        item.id = id;
        self.total_bytes_hint = self.total_bytes_hint.saturating_add(item.total_bytes);
        let idx = self.items.len();
        self.items.push(item);
        self.index_by_id.insert(id, idx);
        self.pending_ids.push_back(id);
        self.trim_history_if_needed();
        id
    }

    fn trim_history_if_needed(&mut self) {
        if self.items.len() <= self.max_history {
            return;
        }
        // Only drop oldest finished entries to preserve active/queued rows.
        let mut keep = Vec::with_capacity(self.max_history);
        let mut dropped = 0usize;
        let to_drop = self.items.len().saturating_sub(self.max_history);
        for item in self.items.drain(..) {
            let finished = matches!(
                item.status,
                TransferStatus::Done | TransferStatus::Skipped | TransferStatus::Cancelled
            );
            if finished && dropped < to_drop {
                dropped += 1;
            } else {
                keep.push(item);
            }
        }
        self.items = keep;
        self.index_by_id.clear();
        for (i, item) in self.items.iter().enumerate() {
            self.index_by_id.insert(item.id, i);
        }
    }

    fn total_transferred_now(&self) -> u64 {
        let active_sum: u64 = self
            .items
            .iter()
            .filter(|i| matches!(i.status, TransferStatus::Streaming))
            .map(|i| i.transferred_bytes)
            .sum();
        self.completed_bytes.saturating_add(active_sum)
    }

    fn sample_speed(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_sample_at).as_secs_f64();
        if elapsed < 0.25 {
            return;
        }
        let cur = self.total_transferred_now();
        let delta = cur.saturating_sub(self.last_sample_bytes);
        let inst = (delta as f64) / elapsed;
        let any_active = self.items.iter().any(|i| matches!(i.status, TransferStatus::Streaming));
        if any_active {
            if self.ewma_bps <= 1.0 {
                self.ewma_bps = inst;
            } else {
                self.ewma_bps = 0.35 * inst + 0.65 * self.ewma_bps;
            }
            if self.speed_history.len() >= 60 {
                self.speed_history.pop_front();
            }
            self.speed_history.push_back((self.ewma_bps / (1024.0 * 1024.0)) as f32);
        } else {
            self.ewma_bps = 0.0;
            if self.speed_history.back().copied().unwrap_or(0.0) > 0.01 {
                if self.speed_history.len() >= 60 {
                    self.speed_history.pop_front();
                }
                self.speed_history.push_back(0.0);
            }
        }
        self.last_sample_at = now;
        self.last_sample_bytes = cur;
    }

    fn snapshot(&mut self, paused: bool) -> QueueSnapshot {
        self.sample_speed();
        let mut done_files = 0usize;
        let mut failed_files = 0usize;
        let mut active_files = 0usize;
        let mut total_bytes = 0u64;
        let mut transferred_bytes = 0u64;
        for it in &self.items {
            total_bytes = total_bytes.saturating_add(it.total_bytes);
            transferred_bytes = transferred_bytes.saturating_add(it.transferred_bytes);
            match it.status {
                TransferStatus::Done | TransferStatus::Skipped => done_files += 1,
                TransferStatus::Failed(_) => failed_files += 1,
                TransferStatus::Streaming => active_files += 1,
                _ => {}
            }
        }
        let rem = total_bytes.saturating_sub(transferred_bytes);
        let eta_secs = if self.ewma_bps > 1024.0 && rem > 0 {
            Some(rem as f64 / self.ewma_bps)
        } else {
            None
        };
        QueueSnapshot {
            items: self.items.clone(),
            total_files: self.items.len(),
            done_files,
            failed_files,
            active_files,
            scanning: self.scanning,
            paused,
            total_bytes,
            transferred_bytes,
            aggregate_speed_bps: self.ewma_bps,
            eta_secs,
            speed_history: self.speed_history.iter().copied().collect(),
            pending_conflict: self.pending_conflict.clone(),
        }
    }
}

pub struct TransferEngine {
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    paused: Arc<AtomicBool>,
    cancel_all: Arc<AtomicBool>,
    req_tx: Sender<EnqueueRequest>,
    client_cfg: Arc<Mutex<(String, u64)>>,
    active_counter: Arc<AtomicU64>,
}

impl TransferEngine {
    pub fn new(adb_addr: String, timeout_secs: u64) -> Self {
        let shared = Arc::new((Mutex::new(SharedState::new()), Condvar::new()));
        let paused = Arc::new(AtomicBool::new(false));
        let cancel_all = Arc::new(AtomicBool::new(false));
        let client_cfg = Arc::new(Mutex::new((adb_addr, timeout_secs)));
        let active_counter = Arc::new(AtomicU64::new(0));
        let (req_tx, req_rx): (Sender<EnqueueRequest>, Receiver<EnqueueRequest>) = unbounded();

        let shared_scan = shared.clone();
        let cfg_scan = client_cfg.clone();
        let paused_scan = paused.clone();
        let cancel_scan = cancel_all.clone();

        thread::Builder::new()
            .name("transfer-scanner".into())
            .spawn(move || {
                scanner_loop(req_rx, shared_scan, cfg_scan, paused_scan, cancel_scan);
            })
            .expect("spawn transfer-scanner");

        Self {
            shared,
            paused,
            cancel_all,
            req_tx,
            client_cfg,
            active_counter,
        }
    }

    pub fn update_connection(&self, addr: String, timeout_secs: u64) {
        *self.client_cfg.lock().unwrap() = (addr, timeout_secs);
    }

    pub fn enqueue(&self, req: EnqueueRequest) {
        self.cancel_all.store(false, Ordering::Relaxed);
        {
            let (lock, _) = &*self.shared;
            let mut st = lock.lock().unwrap();
            st.scanning = true;
        }
        let _ = self.req_tx.send(req);
    }

    #[allow(dead_code)]
    pub fn set_paused(&self, p: bool) {
        self.paused.store(p, Ordering::Relaxed);
    }

    pub fn toggle_pause(&self) -> bool {
        let prev = self.paused.load(Ordering::Relaxed);
        self.paused.store(!prev, Ordering::Relaxed);
        !prev
    }

    pub fn cancel_item(&self, id: u64) {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().unwrap();
        if let Some(job) = st.active_jobs.get(&id) {
            job.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(&idx) = st.index_by_id.get(&id) {
            if matches!(st.items[idx].status, TransferStatus::Queued) {
                st.items[idx].status = TransferStatus::Cancelled;
            }
        }
        st.pending_ids.retain(|x| *x != id);
        cvar.notify_all();
    }

    pub fn cancel_all(&self) {
        self.cancel_all.store(true, Ordering::Relaxed);
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().unwrap();
        for job in st.active_jobs.values() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        for item in &mut st.items {
            if matches!(item.status, TransferStatus::Queued) {
                item.status = TransferStatus::Cancelled;
            }
        }
        st.pending_ids.clear();
        if let Some(prompt) = st.pending_conflict.take() {
            let _ = prompt.reply.send(ConflictDecision::CancelAll);
        }
        cvar.notify_all();
    }

    pub fn retry_failed(&self, default_policy: ConflictPolicy, io_buffer_kib: usize, use_v2_sync: bool) {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().unwrap();
        let mut failed_batches: Vec<TransferItem> = Vec::new();
        for item in &mut st.items {
            if matches!(item.status, TransferStatus::Failed(_) | TransferStatus::Cancelled) {
                item.status = TransferStatus::Queued;
                item.transferred_bytes = 0;
                item.speed_bps = 0.0;
                failed_batches.push(item.clone());
            }
        }
        if !failed_batches.is_empty() {
            self.cancel_all.store(false, Ordering::Relaxed);
            let mut ids: Vec<u64> = failed_batches.iter().map(|i| i.id).collect();
            for id in ids.drain(..) {
                st.pending_ids.push_back(id);
            }
            drop(st);
            cvar.notify_all();
            let cfg = self.client_cfg.lock().unwrap().clone();
            let shared = self.shared.clone();
            let paused = self.paused.clone();
            let cancel_all = self.cancel_all.clone();
            let counter = self.active_counter.clone();
            thread::Builder::new()
                .name("transfer-retry-worker".into())
                .spawn(move || {
                    let client = AdbClient::new(cfg.0, cfg.1);
                    run_worker_loop(
                        client,
                        shared,
                        paused,
                        cancel_all,
                        default_policy,
                        io_buffer_kib * 1024,
                        use_v2_sync,
                        counter,
                        0.0,
                        false,
                    );
                })
                .ok();
        }
    }

    pub fn clear_completed(&self) {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().unwrap();
        st.items.retain(|it| {
            !matches!(
                it.status,
                TransferStatus::Done | TransferStatus::Skipped | TransferStatus::Cancelled
            )
        });
        st.index_by_id.clear();
        let reindex: Vec<(u64, usize)> = st
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| (item.id, i))
            .collect();
        for (id, i) in reindex {
            st.index_by_id.insert(id, i);
        }
        if st.items.is_empty() {
            st.completed_bytes = 0;
            st.total_bytes_hint = 0;
            st.last_sample_bytes = 0;
            st.speed_history.clear();
            st.conflict_override = None;
        }
    }

    pub fn resolve_conflict(&self, decision: ConflictDecision) {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().unwrap();
        if matches!(
            decision,
            ConflictDecision::OverwriteAll | ConflictDecision::SkipAll
        ) {
            st.conflict_override = Some(decision);
        }
        if let Some(prompt) = st.pending_conflict.take() {
            let _ = prompt.reply.send(decision);
        }
    }

    pub fn snapshot(&self) -> QueueSnapshot {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().unwrap();
        st.snapshot(self.paused.load(Ordering::Relaxed))
    }

    pub fn has_activity(&self) -> bool {
        let (lock, _) = &*self.shared;
        let st = lock.lock().unwrap();
        st.scanning || !st.active_jobs.is_empty() || !st.pending_ids.is_empty()
    }
}

fn scanner_loop(
    req_rx: Receiver<EnqueueRequest>,
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    cfg_mutex: Arc<Mutex<(String, u64)>>,
    paused: Arc<AtomicBool>,
    cancel_all: Arc<AtomicBool>,
) {
    let counter = Arc::new(AtomicU64::new(0));
    while let Ok(req) = req_rx.recv() {
        let (addr, timeout_secs) = cfg_mutex.lock().unwrap().clone();
        let client = AdbClient::new(addr, timeout_secs);

        {
            let (lock, _) = &*shared;
            let mut st = lock.lock().unwrap();
            st.scanning = true;
            st.conflict_override = None;
        }

        // Collect tar-eligible push files lazily if turbo mode is enabled and not using root.
        let mut discovered_push_files: Vec<(PathBuf, String, u64)> = Vec::new();
        let turbo_eligible = req.tar_turbo_enabled
            && matches!(req.direction, TransferDirection::Push)
            && !req.use_root;

        // If NOT tar-turbo, spawn workers immediately so streaming begins BEFORE scanning finishes!
        let mut spawned_workers = Vec::new();
        if !turbo_eligible {
            let workers = req.concurrency.clamp(1, 4);
            for wi in 0..workers {
                let c = client.clone();
                let sh = shared.clone();
                let p = paused.clone();
                let ca = cancel_all.clone();
                let pol = req.conflict_policy.clone();
                let buf_bytes = req.io_buffer_kib.clamp(64, 512) * 1024;
                let v2 = req.use_v2_sync;
                let cnt = counter.clone();
                let rate = req.bandwidth_limit_mibs.max(0.0) * 1024.0 * 1024.0;
                let verify = req.auto_verify_sha256;
                let h = thread::Builder::new()
                    .name(format!("transfer-worker-{wi}"))
                    .spawn(move || {
                        run_worker_loop(c, sh, p, ca, pol, buf_bytes, v2, cnt, rate, verify)
                    })
                    .ok();
                if let Some(handle) = h {
                    spawned_workers.push(handle);
                }
            }
        }

        match req.direction {
            TransferDirection::Push => {
                for src in &req.sources {
                    if cancel_all.load(Ordering::Relaxed) {
                        break;
                    }
                    let src_path = PathBuf::from(src);
                    let root_name = src_path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "item".into());
                    let mut stack = vec![(src_path, root_name)];
                    while let Some((cur, rel)) = stack.pop() {
                        if cancel_all.load(Ordering::Relaxed) {
                            break;
                        }
                        let meta = match fs::metadata(&cur) {
                            Ok(m) => m,
                            Err(e) => {
                                let (lock, _) = &*shared;
                                let mut st = lock.lock().unwrap();
                                st.push_item(TransferItem {
                                    id: 0,
                                    serial: req.serial.clone(),
                                    direction: TransferDirection::Push,
                                    source: cur.to_string_lossy().to_string(),
                                    dest: join_remote(&req.dest_dir, &rel),
                                    use_root: req.use_root,
                                    adbd_is_root: req.adbd_is_root,
                                    total_bytes: 0,
                                    transferred_bytes: 0,
                                    status: TransferStatus::Failed(format!("Local stat error: {e}")),
                                    speed_bps: 0.0,
                                    verify: VerifyState::NotRequested,
                                    resumed_from: None,
                                    retries: 0,
                                });
                                continue;
                            }
                        };
                        if meta.is_dir() {
                            if let Ok(rd) = fs::read_dir(&cur) {
                                for entry in rd.flatten() {
                                    let child = entry.path();
                                    let cname = entry.file_name().to_string_lossy().to_string();
                                    let child_rel = format!("{}/{}", rel.trim_end_matches('/'), cname);
                                    stack.push((child, child_rel));
                                }
                            }
                        } else if meta.is_file() {
                            let size = meta.len();
                            if turbo_eligible {
                                discovered_push_files.push((cur, rel, size));
                            } else {
                                let (lock, cvar) = &*shared;
                                let mut st = lock.lock().unwrap();
                                st.push_item(TransferItem {
                                    id: 0,
                                    serial: req.serial.clone(),
                                    direction: TransferDirection::Push,
                                    source: cur.to_string_lossy().to_string(),
                                    dest: join_remote(&req.dest_dir, &rel),
                                    use_root: req.use_root,
                                    adbd_is_root: req.adbd_is_root,
                                    total_bytes: size,
                                    transferred_bytes: 0,
                                    status: TransferStatus::Queued,
                                    speed_bps: 0.0,
                                    verify: VerifyState::NotRequested,
                                    resumed_from: None,
                                    retries: 0,
                                });
                                cvar.notify_one();
                            }
                        }
                    }
                }
            }
            TransferDirection::Pull => {
                let root_sess = if req.use_root {
                    Some(RootSession::new(client.clone(), req.serial.clone(), req.adbd_is_root))
                } else {
                    None
                };
                let mut sync_opt = if !req.use_root {
                    SyncClient::connect(&client, &req.serial).ok()
                } else {
                    None
                };

                for src in &req.sources {
                    if cancel_all.load(Ordering::Relaxed) {
                        break;
                    }
                    let root_name = file_name_remote(src).to_string();
                    let mut stack = vec![(src.clone(), root_name)];
                    while let Some((cur, rel)) = stack.pop() {
                        if cancel_all.load(Ordering::Relaxed) {
                            break;
                        }
                        if let Some(ref rs) = root_sess {
                            if let Ok(entries) = crate::adb::root::list_dir_root(rs, &cur) {
                                if !entries.is_empty() {
                                    for e in entries {
                                        let child_rel = format!("{}/{}", rel.trim_end_matches('/'), e.name);
                                        if e.is_dir {
                                            stack.push((e.path, child_rel));
                                        } else {
                                            enqueue_pull_file(&shared, &req, e.path, &child_rel, e.size);
                                        }
                                    }
                                    continue;
                                }
                            }
                            enqueue_pull_file(&shared, &req, cur, &rel, 0);
                        } else if let Some(sync) = sync_opt.as_mut() {
                            match sync.stat(&cur, req.use_v2_sync) {
                                Ok(Some(meta)) if meta.is_dir => {
                                    match sync.list_dir(&cur, req.use_v2_sync) {
                                        Ok(entries) => {
                                            for e in entries {
                                                let child_rel =
                                                    format!("{}/{}", rel.trim_end_matches('/'), e.name);
                                                if e.is_dir {
                                                    stack.push((e.path, child_rel));
                                                } else if !e.is_symlink {
                                                    enqueue_pull_file(&shared, &req, e.path, &child_rel, e.size);
                                                }
                                            }
                                        }
                                        Err(e) => {
                                            let (lock, _) = &*shared;
                                            let mut st = lock.lock().unwrap();
                                            st.push_item(TransferItem {
                                                id: 0,
                                                serial: req.serial.clone(),
                                                direction: TransferDirection::Pull,
                                                source: cur,
                                                dest: local_dest_from_rel(&req.dest_dir, &rel),
                                                use_root: false,
                                                adbd_is_root: false,
                                                total_bytes: 0,
                                                transferred_bytes: 0,
                                                status: TransferStatus::Failed(format!("List failed: {e}")),
                                                speed_bps: 0.0,
                                                verify: VerifyState::NotRequested,
                                                resumed_from: None,
                                                retries: 0,
                                            });
                                        }
                                    }
                                }
                                Ok(Some(meta)) => {
                                    enqueue_pull_file(&shared, &req, cur, &rel, meta.size);
                                }
                                _ => {
                                    enqueue_pull_file(&shared, &req, cur, &rel, 0);
                                }
                            }
                        } else {
                            enqueue_pull_file(&shared, &req, cur, &rel, 0);
                        }
                    }
                }
                if let Some(s) = sync_opt {
                    s.quit();
                }
            }
        }

        // Handle tar turbo push decision once scan finishes.
        if turbo_eligible && !discovered_push_files.is_empty() {
            let count = discovered_push_files.len();
            let total_bytes: u64 = discovered_push_files.iter().map(|(_, _, sz)| *sz).sum();
            let avg_kib = (total_bytes / (count as u64).max(1)) / 1024;
            if count >= req.tar_turbo_min_files && avg_kib <= req.tar_turbo_max_avg_kib {
                run_tar_turbo_push(
                    &client,
                    &shared,
                    &req,
                    discovered_push_files,
                    total_bytes,
                    &paused,
                    &cancel_all,
                );
            } else {
                {
                    let (lock, cvar) = &*shared;
                    let mut st = lock.lock().unwrap();
                    for (local_p, rel, sz) in discovered_push_files {
                        st.push_item(TransferItem {
                            id: 0,
                            serial: req.serial.clone(),
                            direction: TransferDirection::Push,
                            source: local_p.to_string_lossy().to_string(),
                            dest: join_remote(&req.dest_dir, &rel),
                            use_root: false,
                            adbd_is_root: req.adbd_is_root,
                            total_bytes: sz,
                            transferred_bytes: 0,
                            status: TransferStatus::Queued,
                            speed_bps: 0.0,
                            verify: VerifyState::NotRequested,
                            resumed_from: None,
                            retries: 0,
                        });
                    }
                    cvar.notify_all();
                }
                let workers = req.concurrency.clamp(1, 4);
                for wi in 0..workers {
                    let c = client.clone();
                    let sh = shared.clone();
                    let p = paused.clone();
                    let ca = cancel_all.clone();
                    let pol = req.conflict_policy.clone();
                    let buf_bytes = req.io_buffer_kib.clamp(64, 512) * 1024;
                    let v2 = req.use_v2_sync;
                    let cnt = counter.clone();
                    let rate = req.bandwidth_limit_mibs.max(0.0) * 1024.0 * 1024.0;
                    let verify = req.auto_verify_sha256;
                    if let Ok(h) = thread::Builder::new()
                        .name(format!("transfer-worker-{wi}"))
                        .spawn(move || {
                            run_worker_loop(c, sh, p, ca, pol, buf_bytes, v2, cnt, rate, verify)
                        })
                    {
                        spawned_workers.push(h);
                    }
                }
            }
        }

        {
            let (lock, cvar) = &*shared;
            let mut st = lock.lock().unwrap();
            st.scanning = false;
            cvar.notify_all();
        }

        for h in spawned_workers {
            let _ = h.join();
        }
    }
}

fn enqueue_pull_file(
    shared: &Arc<(Mutex<SharedState>, Condvar)>,
    req: &EnqueueRequest,
    remote_path: String,
    rel: &str,
    size: u64,
) {
    let (lock, cvar) = &**shared;
    let mut st = lock.lock().unwrap();
    st.push_item(TransferItem {
        id: 0,
        serial: req.serial.clone(),
        direction: TransferDirection::Pull,
        source: remote_path,
        dest: local_dest_from_rel(&req.dest_dir, rel),
        use_root: req.use_root,
        adbd_is_root: req.adbd_is_root,
        total_bytes: size,
        transferred_bytes: 0,
        status: TransferStatus::Queued,
        speed_bps: 0.0,
        verify: VerifyState::NotRequested,
        resumed_from: None,
        retries: 0,
    });
    cvar.notify_one();
}

fn local_dest_from_rel(dest_dir: &str, rel: &str) -> String {
    let mut pb = PathBuf::from(dest_dir);
    for seg in rel.split('/') {
        if !seg.is_empty() && seg != "." && seg != ".." {
            pb.push(seg);
        }
    }
    pb.to_string_lossy().to_string()
}

fn run_tar_turbo_push(
    client: &AdbClient,
    shared: &Arc<(Mutex<SharedState>, Condvar)>,
    req: &EnqueueRequest,
    files: Vec<(PathBuf, String, u64)>,
    total_bytes: u64,
    paused: &Arc<AtomicBool>,
    cancel_all: &Arc<AtomicBool>,
) {
    let count = files.len();
    let cancel_item = Arc::new(AtomicBool::new(false));
    let id = {
        let (lock, _) = &**shared;
        let mut st = lock.lock().unwrap();
        let id = st.push_item(TransferItem {
            id: 0,
            serial: req.serial.clone(),
            direction: TransferDirection::Push,
            source: format!("[Tar Turbo] {count} files"),
            dest: req.dest_dir.clone(),
            use_root: false,
            adbd_is_root: req.adbd_is_root,
            total_bytes,
            transferred_bytes: 0,
            status: TransferStatus::Streaming,
            speed_bps: 0.0,
            verify: VerifyState::NotRequested,
            resumed_from: None,
            retries: 0,
        });
        st.pending_ids.retain(|x| *x != id);
        st.active_jobs.insert(
            id,
            ActiveJob {
                cancel: cancel_item.clone(),
            },
        );
        id
    };

    let pairs: Vec<(PathBuf, String)> = files.into_iter().map(|(p, r, _)| (p, r)).collect();
    let started = Instant::now();
    let res = push_tar_batch(
        client,
        &req.serial,
        &pairs,
        &req.dest_dir,
        total_bytes,
        if cancel_all.load(Ordering::Relaxed) {
            cancel_all.as_ref()
        } else {
            cancel_item.as_ref()
        },
        paused.as_ref(),
        |p: TransferProgress| {
            let (lock, _) = &**shared;
            let mut st = lock.lock().unwrap();
            if let Some(&idx) = st.index_by_id.get(&id) {
                st.items[idx].transferred_bytes = p.transferred;
                st.items[idx].total_bytes = p.total;
                let elapsed = started.elapsed().as_secs_f64().max(0.05);
                st.items[idx].speed_bps = p.transferred as f64 / elapsed;
            }
        },
    );

    let (lock, _) = &**shared;
    let mut st = lock.lock().unwrap();
    st.active_jobs.remove(&id);
    if let Some(&idx) = st.index_by_id.get(&id) {
        match res {
            Ok(bytes) => {
                st.items[idx].status = TransferStatus::Done;
                st.items[idx].transferred_bytes = bytes;
                st.completed_bytes = st.completed_bytes.saturating_add(bytes);
            }
            Err(AdbError::Cancelled) => {
                st.items[idx].status = TransferStatus::Cancelled;
            }
            Err(e) => {
                st.items[idx].status = TransferStatus::Failed(format!("Tar Turbo failed: {e}"));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_worker_loop(
    client: AdbClient,
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    paused: Arc<AtomicBool>,
    cancel_all: Arc<AtomicBool>,
    default_policy: ConflictPolicy,
    io_buf_bytes: usize,
    use_v2_sync: bool,
    _active_counter: Arc<AtomicU64>,
    rate_bps: f64,
    auto_verify: bool,
) {
    loop {
        let (item, cancel_flag) = {
            let (lock, cvar) = &*shared;
            let mut st = lock.lock().unwrap();
            loop {
                if cancel_all.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(id) = st.pending_ids.pop_front() {
                    if let Some(&idx) = st.index_by_id.get(&id) {
                        if matches!(st.items[idx].status, TransferStatus::Queued) {
                            let cf = Arc::new(AtomicBool::new(false));
                            st.items[idx].status = TransferStatus::Streaming;
                            st.active_jobs.insert(id, ActiveJob { cancel: cf.clone() });
                            break (st.items[idx].clone(), cf);
                        }
                    }
                    continue;
                }
                if !st.scanning {
                    return;
                }
                st = cvar.wait_timeout(st, Duration::from_millis(100)).unwrap().0;
            }
        };

        let result = process_single_item(
            &client,
            &shared,
            &item,
            &default_policy,
            io_buf_bytes,
            use_v2_sync,
            &cancel_flag,
            &paused,
            rate_bps,
            auto_verify,
        );

        let (lock, _) = &*shared;
        let mut st = lock.lock().unwrap();
        st.active_jobs.remove(&item.id);
        if let Some(&idx) = st.index_by_id.get(&item.id) {
            match result {
                Ok(ItemOutcome::Transferred(bytes, final_dest, verify, resumed_from)) => {
                    st.items[idx].dest = final_dest;
                    st.items[idx].status = TransferStatus::Done;
                    st.items[idx].transferred_bytes = bytes;
                    st.items[idx].total_bytes = st.items[idx].total_bytes.max(bytes);
                    st.items[idx].verify = verify;
                    st.items[idx].resumed_from = resumed_from;
                    st.completed_bytes = st.completed_bytes.saturating_add(bytes);
                }
                Ok(ItemOutcome::Skipped) => {
                    st.items[idx].status = TransferStatus::Skipped;
                }
                Err(AdbError::Cancelled) => {
                    st.items[idx].status = TransferStatus::Cancelled;
                }
                Err(e) => {
                    st.items[idx].status = TransferStatus::Failed(e.to_string());
                }
            }
        }
    }
}

enum ItemOutcome {
    Transferred(u64, String, VerifyState, Option<u64>),
    Skipped,
}

#[allow(clippy::too_many_arguments)]
fn process_single_item(
    client: &AdbClient,
    shared: &Arc<(Mutex<SharedState>, Condvar)>,
    item: &TransferItem,
    default_policy: &ConflictPolicy,
    io_buf_bytes: usize,
    use_v2_sync: bool,
    cancel: &AtomicBool,
    paused: &AtomicBool,
    rate_bps: f64,
    auto_verify: bool,
) -> Result<ItemOutcome, AdbError> {
    let mut final_dest = item.dest.clone();
    let mut resume_from: Option<u64> = None;

    // Conflict check before starting stream.
    let existing_size = match item.direction {
        TransferDirection::Push => {
            if item.use_root {
                None
            } else {
                match SyncClient::connect(client, &item.serial) {
                    Ok(mut s) => {
                        let st = s.stat(&item.dest, use_v2_sync).ok().flatten().map(|e| e.size);
                        s.quit();
                        st
                    }
                    Err(_) => None,
                }
            }
        }
        TransferDirection::Pull => fs::metadata(&item.dest).ok().map(|m| m.len()),
    };

    if let Some(dst_size) = existing_size {
        let decision = resolve_conflict_blocking(
            shared,
            item,
            default_policy,
            item.total_bytes,
            dst_size,
        );
        match decision {
            ConflictDecision::Overwrite | ConflictDecision::OverwriteAll => {}
            ConflictDecision::Skip | ConflictDecision::SkipAll => {
                return Ok(ItemOutcome::Skipped);
            }
            ConflictDecision::CancelAll => {
                return Err(AdbError::Cancelled);
            }
            ConflictDecision::Resume => {
                if !item.use_root && dst_size > 0 && dst_size < item.total_bytes {
                    resume_from = Some(dst_size);
                }
            }
            ConflictDecision::AutoRename => {
                final_dest = make_unique_name(&final_dest, item.direction);
            }
        }
    }

    let started = Instant::now();
    let item_id = item.id;
    let progress_cb = |p: TransferProgress| {
        let (lock, _) = &**shared;
        let mut st = lock.lock().unwrap();
        if let Some(&idx) = st.index_by_id.get(&item_id) {
            st.items[idx].transferred_bytes = p.transferred;
            if p.total > 0 {
                st.items[idx].total_bytes = p.total;
            }
            let elapsed = started.elapsed().as_secs_f64().max(0.05);
            st.items[idx].speed_bps = p.transferred as f64 / elapsed;
        }
    };

    let bytes = match item.direction {
        TransferDirection::Push => {
            let local_path = PathBuf::from(&item.source);
            if item.use_root {
                let root = RootSession::new(client.clone(), item.serial.clone(), item.adbd_is_root);
                root_push_staged(
                    client,
                    &item.serial,
                    &root,
                    &local_path,
                    &final_dest,
                    io_buf_bytes,
                    cancel,
                    paused,
                    progress_cb,
                )?
            } else if let Some(off) = resume_from {
                push_append_shell(
                    client,
                    &item.serial,
                    &local_path,
                    off,
                    &final_dest,
                    io_buf_bytes,
                    cancel,
                    paused,
                    rate_bps,
                    progress_cb,
                )?
            } else {
                let mut sync = SyncClient::connect(client, &item.serial)?;
                let res = sync.push_file_limited(
                    &local_path,
                    &final_dest,
                    0o100644,
                    io_buf_bytes,
                    cancel,
                    paused,
                    rate_bps,
                    progress_cb,
                );
                sync.quit();
                res?
            }
        }
        TransferDirection::Pull => {
            let local_path = PathBuf::from(&final_dest);
            if item.use_root {
                root_pull_stream(
                    client,
                    &item.serial,
                    item.adbd_is_root,
                    &item.source,
                    &local_path,
                    item.total_bytes,
                    io_buf_bytes,
                    cancel,
                    paused,
                    progress_cb,
                )?
            } else if let Some(off) = resume_from {
                pull_resume_shell(
                    client,
                    &item.serial,
                    &item.source,
                    &local_path,
                    off,
                    item.total_bytes,
                    io_buf_bytes,
                    cancel,
                    paused,
                    rate_bps,
                    progress_cb,
                )?
            } else {
                let mut sync = SyncClient::connect(client, &item.serial)?;
                let res = sync.pull_file_limited(
                    &item.source,
                    &local_path,
                    item.total_bytes,
                    io_buf_bytes,
                    cancel,
                    paused,
                    rate_bps,
                    progress_cb,
                );
                sync.quit();
                res?
            }
        }
    };

    let verify = if auto_verify {
        verify_transfer_sha256(client, item, &final_dest)
    } else {
        VerifyState::NotRequested
    };

    Ok(ItemOutcome::Transferred(bytes, final_dest, verify, resume_from))
}

fn verify_transfer_sha256(client: &AdbClient, item: &TransferItem, final_dest: &str) -> VerifyState {
    let local_path = match item.direction {
        TransferDirection::Push => PathBuf::from(&item.source),
        TransferDirection::Pull => PathBuf::from(final_dest),
    };
    let remote_path = match item.direction {
        TransferDirection::Push => final_dest,
        TransferDirection::Pull => item.source.as_str(),
    };
    let local_hash = match local_sha256(&local_path) {
        Ok(h) => h,
        Err(e) => return VerifyState::Mismatch(format!("local hash error: {e}")),
    };
    let q = crate::adb::shell_quote(remote_path);
    let cmd = format!("sha256sum {q}");
    let out = if item.use_root {
        let root = RootSession::new(client.clone(), item.serial.clone(), item.adbd_is_root);
        root.exec(&cmd, 4096).map(|(o, _)| o)
    } else {
        client.shell_exec(&item.serial, &cmd, 4096)
    };
    match out {
        Ok(o) => match parse_sha256_output(&o) {
            Some(remote_hash) if remote_hash == local_hash => VerifyState::Verified,
            Some(remote_hash) => VerifyState::Mismatch(format!("{local_hash} != {remote_hash}")),
            None => VerifyState::Mismatch("sha256sum unavailable".into()),
        },
        Err(e) => VerifyState::Mismatch(format!("remote hash error: {e}")),
    }
}

fn resolve_conflict_blocking(
    shared: &Arc<(Mutex<SharedState>, Condvar)>,
    item: &TransferItem,
    default_policy: &ConflictPolicy,
    src_size: u64,
    dst_size: u64,
) -> ConflictDecision {
    match default_policy {
        ConflictPolicy::Overwrite => return ConflictDecision::Overwrite,
        ConflictPolicy::Skip => return ConflictDecision::Skip,
        ConflictPolicy::Rename => return ConflictDecision::AutoRename,
        ConflictPolicy::Ask => {}
    }

    let rx = {
        let (lock, _) = &**shared;
        let mut st = lock.lock().unwrap();
        if let Some(ov) = st.conflict_override {
            return ov;
        }
        let (tx, rx) = bounded(1);
        let file_name = match item.direction {
            TransferDirection::Push => file_name_remote(&item.dest).to_string(),
            TransferDirection::Pull => PathBuf::from(&item.dest)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| item.dest.clone()),
        };
        st.pending_conflict = Some(ConflictPrompt {
            id: item.id,
            item_id: item.id,
            file_name,
            direction: item.direction,
            src_size,
            dst_size,
            dst_path: item.dest.clone(),
            reply: tx,
        });
        rx
    };

    rx.recv().unwrap_or(ConflictDecision::Skip)
}

fn make_unique_name(path: &str, dir: TransferDirection) -> String {
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
    match dir {
        TransferDirection::Push => {
            if let Some(dot) = path.rfind('.') {
                if path.rfind('/').map(|sl| dot > sl).unwrap_or(true) {
                    return format!("{}_{}{}", &path[..dot], stamp, &path[dot..]);
                }
            }
            format!("{path}_{stamp}")
        }
        TransferDirection::Pull => {
            let pb = PathBuf::from(path);
            let stem = pb
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".into());
            let ext = pb.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            let mut out = pb.clone();
            out.set_file_name(format!("{stem}_{stamp}{ext}"));
            out.to_string_lossy().to_string()
        }
    }
}
