use crate::adb::root::{extract_between_markers, local_sha256, parse_mounts};
use crate::adb::tracker::parse_devices_l;
use crate::adb::{
    format_bytes, format_duration, format_mode, join_remote, normalize_remote, parent_remote,
    shell_quote, AdbClient, AdbError, SyncClient,
};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::thread;
use uuid::Uuid;

fn read_cmd(s: &mut TcpStream) -> String {
    let mut len_buf = [0u8; 4];
    s.read_exact(&mut len_buf).unwrap();
    let len = usize::from_str_radix(std::str::from_utf8(&len_buf).unwrap(), 16).unwrap();
    let mut buf = vec![0u8; len];
    s.read_exact(&mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

fn spawn_mock_adb_server<F>(handler: F) -> (String, thread::JoinHandle<()>)
where
    F: FnOnce(TcpStream) + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let h = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        handler(stream);
    });
    (addr, h)
}

#[test]
fn test_lis2_64bit_unicode_symlink() {
    let (addr, h) = spawn_mock_adb_server(|mut s| {
        assert_eq!(read_cmd(&mut s), "host:transport:TEST123");
        s.write_all(b"OKAY").unwrap();
        assert_eq!(read_cmd(&mut s), "sync:");
        s.write_all(b"OKAY").unwrap();

        let mut req = [0u8; 8];
        s.read_exact(&mut req).unwrap();
        assert_eq!(&req[..4], b"LIS2");
        let plen = u32::from_le_bytes(req[4..8].try_into().unwrap()) as usize;
        let mut path = vec![0u8; plen];
        s.read_exact(&mut path).unwrap();
        assert_eq!(String::from_utf8(path).unwrap(), "/sdcard");

        // Entry 1: >4 GiB file with unicode and spaces
        let name1 = "巨大 backup (2026).img".as_bytes();
        let big_size: u64 = 6 * 1024 * 1024 * 1024 + 12345;
        s.write_all(b"DNT2").unwrap();
        let mut fixed = [0u8; 72];
        fixed[20..24].copy_from_slice(&0o100644u32.to_le_bytes()); // mode
        fixed[28..32].copy_from_slice(&1000u32.to_le_bytes()); // uid
        fixed[32..36].copy_from_slice(&1000u32.to_le_bytes()); // gid
        fixed[36..44].copy_from_slice(&big_size.to_le_bytes()); // size (64-bit)
        fixed[52..60].copy_from_slice(&1_735_000_000i64.to_le_bytes()); // mtime
        fixed[68..72].copy_from_slice(&(name1.len() as u32).to_le_bytes());
        s.write_all(&fixed).unwrap();
        s.write_all(name1).unwrap();

        // Entry 2: symlink
        let name2 = "latest_link".as_bytes();
        s.write_all(b"DNT2").unwrap();
        let mut fixed2 = [0u8; 72];
        fixed2[20..24].copy_from_slice(&0o120777u32.to_le_bytes());
        fixed2[68..72].copy_from_slice(&(name2.len() as u32).to_le_bytes());
        s.write_all(&fixed2).unwrap();
        s.write_all(name2).unwrap();

        // DONE
        s.write_all(b"DONE").unwrap();
        s.write_all(&[0u8; 72]).unwrap();
    });

    let client = AdbClient::new(addr, 5);
    let mut sync = SyncClient::connect(&client, "TEST123").unwrap();
    let entries = sync.list_dir("/sdcard", true).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].name, "巨大 backup (2026).img");
    assert_eq!(entries[0].size, 6 * 1024 * 1024 * 1024 + 12345);
    assert!(!entries[0].is_dir);
    assert_eq!(entries[1].name, "latest_link");
    assert!(entries[1].is_symlink);
    h.join().unwrap();
}

#[test]
fn test_send_and_recv_streaming_roundtrip() {
    // 2.5 MiB deterministic payload spanning ~40 SYNC DATA frames
    let payload_len = 2 * 1024 * 1024 + 512 * 1024 + 777;
    let payload: Vec<u8> = (0..payload_len)
        .map(|i| ((i * 31 + 17) & 0xFF) as u8)
        .collect();
    let tmp_dir = std::env::temp_dir().join(format!("adbdeck_test_{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let src_file = tmp_dir.join("big.bin");
    let dst_file = tmp_dir.join("pulled.bin");
    fs::write(&src_file, &payload).unwrap();
    let expected_hash = local_sha256(&src_file).unwrap();

    let received_store = Arc::new(Mutex::new(Vec::<u8>::new()));
    let store_srv = received_store.clone();

    let (addr_push, hp) = spawn_mock_adb_server(move |mut s| {
        assert_eq!(read_cmd(&mut s), "host:transport:DEV1");
        s.write_all(b"OKAY").unwrap();
        assert_eq!(read_cmd(&mut s), "sync:");
        s.write_all(b"OKAY").unwrap();

        let mut hdr = [0u8; 8];
        s.read_exact(&mut hdr).unwrap();
        assert_eq!(&hdr[..4], b"SEND");
        let slen = u32::from_le_bytes(hdr[4..8].try_into().unwrap()) as usize;
        let mut spec = vec![0u8; slen];
        s.read_exact(&mut spec).unwrap();
        assert!(String::from_utf8(spec).unwrap().starts_with("/sdcard/big.bin,"));

        let mut acc = Vec::new();
        loop {
            s.read_exact(&mut hdr).unwrap();
            let id = &hdr[..4];
            let len = u32::from_le_bytes(hdr[4..8].try_into().unwrap()) as usize;
            match id {
                b"DATA" => {
                    assert!(len <= 65_536);
                    let mut buf = vec![0u8; len];
                    s.read_exact(&mut buf).unwrap();
                    acc.extend_from_slice(&buf);
                }
                b"DONE" => break,
                other => panic!("unexpected id: {:?}", other),
            }
        }
        *store_srv.lock().unwrap() = acc;
        s.write_all(b"OKAY\0\0\0\0").unwrap();
    });

    let client_p = AdbClient::new(addr_push, 5);
    let mut sync_p = SyncClient::connect(&client_p, "DEV1").unwrap();
    let cancel = AtomicBool::new(false);
    let paused = AtomicBool::new(false);
    let mut last_seen = 0u64;
    let pushed = sync_p
        .push_file(&src_file, "/sdcard/big.bin", 0o100644, 128 * 1024, &cancel, &paused, |p| {
            assert!(p.transferred >= last_seen);
            last_seen = p.transferred;
        })
        .unwrap();
    assert_eq!(pushed as usize, payload_len);
    assert_eq!(last_seen as usize, payload_len);
    sync_p.quit();
    hp.join().unwrap();
    assert_eq!(*received_store.lock().unwrap(), payload);

    // Now test RECV roundtrip
    let payload_for_pull = payload.clone();
    let (addr_pull, hr) = spawn_mock_adb_server(move |mut s| {
        assert_eq!(read_cmd(&mut s), "host:transport:DEV1");
        s.write_all(b"OKAY").unwrap();
        assert_eq!(read_cmd(&mut s), "sync:");
        s.write_all(b"OKAY").unwrap();

        let mut hdr = [0u8; 8];
        s.read_exact(&mut hdr).unwrap();
        assert_eq!(&hdr[..4], b"RECV");
        let plen = u32::from_le_bytes(hdr[4..8].try_into().unwrap()) as usize;
        let mut rpath = vec![0u8; plen];
        s.read_exact(&mut rpath).unwrap();

        for chunk in payload_for_pull.chunks(65_536) {
            s.write_all(b"DATA").unwrap();
            s.write_all(&(chunk.len() as u32).to_le_bytes()).unwrap();
            s.write_all(chunk).unwrap();
        }
        s.write_all(b"DONE\0\0\0\0").unwrap();
    });

    let client_r = AdbClient::new(addr_pull, 5);
    let mut sync_r = SyncClient::connect(&client_r, "DEV1").unwrap();
    let pulled = sync_r
        .pull_file(
            "/sdcard/big.bin",
            &dst_file,
            payload_len as u64,
            128 * 1024,
            &cancel,
            &paused,
            |_| {},
        )
        .unwrap();
    assert_eq!(pulled as usize, payload_len);
    assert_eq!(local_sha256(&dst_file).unwrap(), expected_hash);
    hr.join().unwrap();

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_pull_cancel_cleans_partial_file() {
    let tmp_dir = std::env::temp_dir().join(format!("adbdeck_cancel_{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let dst_file = tmp_dir.join("partial.bin");

    let (addr, h) = spawn_mock_adb_server(move |mut s| {
        let _ = read_cmd(&mut s);
        let _ = s.write_all(b"OKAY");
        let _ = read_cmd(&mut s);
        let _ = s.write_all(b"OKAY");
        let mut hdr = [0u8; 8];
        let _ = s.read_exact(&mut hdr);
        let plen = u32::from_le_bytes(hdr[4..8].try_into().unwrap()) as usize;
        let mut rpath = vec![0u8; plen];
        let _ = s.read_exact(&mut rpath);

        let chunk = vec![0xAAu8; 65_536];
        for _ in 0..20 {
            if s.write_all(b"DATA").is_err()
                || s.write_all(&(chunk.len() as u32).to_le_bytes()).is_err()
                || s.write_all(&chunk).is_err()
            {
                break;
            }
        }
    });

    let client = AdbClient::new(addr, 5);
    let mut sync = SyncClient::connect(&client, "DEV1").unwrap();
    let cancel = AtomicBool::new(false);
    let paused = AtomicBool::new(false);
    let res = sync.pull_file(
        "/sdcard/huge.bin",
        &dst_file,
        20 * 65_536,
        65_536,
        &cancel,
        &paused,
        |p| {
            if p.transferred >= 65_536 {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        },
    );
    assert!(matches!(res, Err(AdbError::Cancelled)));
    assert!(!dst_file.exists(), "partial file must be removed after cancel");
    let _ = h.join();
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_helpers_and_root_parsers() {
    assert_eq!(shell_quote("simple"), "'simple'");
    assert_eq!(shell_quote("a'b $HOME"), "'a'\\''b $HOME'");
    assert_eq!(normalize_remote("/sdcard//foo/./bar/../baz/"), "/sdcard/foo/baz");
    assert_eq!(join_remote("/sdcard/", "file.txt"), "/sdcard/file.txt");
    assert_eq!(parent_remote("/sdcard/Download/a.apk"), "/sdcard/Download");
    assert_eq!(parent_remote("/sdcard"), "/");
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(2048), "2.0 KiB");
    assert_eq!(format_mode(0o040755), "drwxr-xr-x");
    assert_eq!(format_mode(0o104755), "-rwsr-xr-x");
    assert_eq!(format_duration(125.0), "2m 05s");

    let devices = parse_devices_l(
        "ZP22223LJZ device product:fogos_g model:moto_g45_5G device:fogos transport_id:4\n\
         192.168.1.20:5555 offline\n",
    );
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].model.as_deref(), Some("moto_g45_5G"));
    assert!(devices[0].state.is_online());
    assert!(devices[1].is_wireless());

    let mounts = parse_mounts(
        "/dev/block/dm-0 /system ext4 ro,seclabel,relatime 0 0\n\
         /dev/block/dm-5 /data f2fs rw,nosuid,nodev 0 0\n",
    );
    assert_eq!(mounts.len(), 2);
    assert!(!mounts[0].read_write);
    assert!(mounts[1].read_write);

    let body = extract_between_markers("noise\n__ADBDECK_S_1__\nhello world\n", "__ADBDECK_S_1__");
    assert_eq!(body, "hello world");
}

#[test]
fn test_massive_queue_stability_5000_files() {
    use crate::transfer::{TransferDirection, TransferEngine};
    // Enqueue 5,000 non-existent local paths -> scanner records failure items without panicking or hanging.
    let engine = TransferEngine::new("127.0.0.1:5037".into(), 5);
    let tmp = std::env::temp_dir().join(format!("adbdeck_mass_{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&tmp).unwrap();
    let mut srcs = Vec::with_capacity(5_000);
    for i in 0..5_000 {
        srcs.push(tmp.join(format!("missing_{i}.bin")).to_string_lossy().to_string());
    }
    engine.enqueue(crate::transfer::queue::EnqueueRequest {
        serial: "NONE".into(),
        direction: TransferDirection::Push,
        sources: srcs,
        dest_dir: "/sdcard/test".into(),
        use_root: false,
        adbd_is_root: false,
        use_v2_sync: true,
        conflict_policy: crate::config::ConflictPolicy::Skip,
        io_buffer_kib: 64,
        concurrency: 1,
        tar_turbo_enabled: false,
        tar_turbo_min_files: 64,
        tar_turbo_max_avg_kib: 128,
        auto_verify_sha256: false,
        bandwidth_limit_mibs: 0.0,
    });
    for _ in 0..100 {
        if !engine.has_activity() {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(50));
    }
    let snap = engine.snapshot();
    assert_eq!(snap.total_files, 5_000);
    assert_eq!(snap.failed_files, 5_000);
    assert!(!snap.scanning);
    let _ = fs::remove_dir_all(&tmp);
}


#[test]
fn test_new_parsers_and_math() {
    use crate::adb::apps::{parse_df_k, parse_module_prop, parse_pm_list_f, parse_pm_package_names};
    use crate::adb::sync::{parse_sha256_output, resume_offset, throttle_delay_secs};

    // df parser
    let df = "Filesystem     1K-blocks     Used Available Use% Mounted on\n\
/dev/block/dm-5  104857600 20971520  83886080  20% /data\n";
    let sp = parse_df_k(df).unwrap();
    assert_eq!(sp.total, 104857600 * 1024);
    assert_eq!(sp.used, 20971520 * 1024);
    assert_eq!(sp.free, 83886080 * 1024);
    let wrapped = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/block/dm-5\n104857600 20971520 83886080 20% /data\n";
    let sp2 = parse_df_k(wrapped).unwrap();
    assert_eq!(sp2.total, 104857600 * 1024);
    assert!(parse_df_k("garbage").is_none());

    // pm list packages -f parser
    let pm = "package:/data/app/~~abc==/com.foo-xyz==/base.apk=com.foo\n\
package:/system/priv-app/Settings/Settings.apk=com.android.settings\n\
bogus line\n";
    let pkgs = parse_pm_list_f(pm);
    assert_eq!(pkgs.len(), 2);
    assert_eq!(pkgs[0].package, "com.android.settings");
    assert!(pkgs[0].is_system);
    assert_eq!(pkgs[1].package, "com.foo");
    assert_eq!(pkgs[1].apk_path, "/data/app/~~abc==/com.foo-xyz==/base.apk");
    assert!(!pkgs[1].is_system);
    assert_eq!(parse_pm_package_names("package:com.a\npackage:com.b\n").len(), 2);

    // module.prop parser
    let props = parse_module_prop("# comment\nid=zygisk-lsposed\nname=LSPosed\nversion=v1.9\nversionCode=7000\ndescription=Test module\n");
    assert_eq!(props.get("id").map(String::as_str), Some("zygisk-lsposed"));
    assert_eq!(props.get("version").map(String::as_str), Some("v1.9"));
    assert_eq!(props.get("description").map(String::as_str), Some("Test module"));

    // bandwidth limiter math
    assert_eq!(throttle_delay_secs(1024, 0.25, 0.0), 0.0);
    let d = throttle_delay_secs(1024 * 1024, 0.25, 1024.0 * 1024.0);
    assert!((d - 0.75).abs() < 1e-6, "delay was {d}");
    assert_eq!(throttle_delay_secs(100, 5.0, 1024.0), 0.0);

    // resume offset framing
    assert_eq!(resume_offset(1000, 0), None);
    assert_eq!(resume_offset(1000, 1000), None);
    assert_eq!(resume_offset(1000, 1001), None);
    assert_eq!(resume_offset(1000, 400), Some(400));

    // sha256sum output parser
    let hash = "a".repeat(64);
    assert_eq!(parse_sha256_output(&format!("{hash}  /sdcard/x\n")), Some(hash.clone()));
    assert_eq!(parse_sha256_output("nothex /x"), None);
}

#[test]
fn test_pull_resume_shell_appends_from_offset() {
    use crate::adb::sync::pull_resume_shell;
    let tmp_dir = std::env::temp_dir().join(format!("adbdeck_resume_{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let dst = tmp_dir.join("partial.bin");
    fs::write(&dst, b"HELLO").unwrap();

    let (addr, h) = spawn_mock_adb_server(move |mut s| {
        assert_eq!(read_cmd(&mut s), "host:transport:DEV1");
        s.write_all(b"OKAY").unwrap();
        let cmd = read_cmd(&mut s);
        assert!(cmd.starts_with("shell:tail -c +6 "), "unexpected cmd: {cmd}");
        s.write_all(b"OKAY").unwrap();
        s.write_all(b"WORLD").unwrap();
    });

    let client = AdbClient::new(addr, 5);
    let cancel = AtomicBool::new(false);
    let paused = AtomicBool::new(false);
    let got = pull_resume_shell(&client, "DEV1", "/sdcard/x.bin", &dst, 5, 10, 65_536, &cancel, &paused, 0.0, |_| {})
        .unwrap();
    assert_eq!(got, 10);
    assert_eq!(fs::read(&dst).unwrap(), b"HELLOWORLD");
    h.join().unwrap();
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
#[ignore]
fn test_live_device_smoke() {
    let client = AdbClient::new("127.0.0.1:5037", 15);
    let raw_devs = client.list_devices().expect("list_devices failed");
    let first = raw_devs
        .iter()
        .find(|l| l.contains("\tdevice") || l.contains(" device "))
        .expect("no online device attached");
    let serial = first.split_whitespace().next().unwrap().to_string();
    println!("Live device: {serial}");

    let feats = client.host_features(&serial).expect("host_features");
    let use_v2 = feats.contains("ls_v2") && feats.contains("stat_v2");
    println!("use_v2={use_v2} features_count={}", feats.len());

    let root = crate::adb::root::probe_root(&client, &serial).expect("probe_root");
    println!("Root probe: {:?} android={} selinux={}", root.kind, root.android_version, root.selinux);

    let mut sync = SyncClient::connect(&client, &serial).expect("open sync");
    let sd = sync.list_dir("/sdcard", use_v2).expect("list /sdcard");
    println!("/sdcard entries: {}", sd.len());

    // Stream a 4 MiB deterministic payload to /data/local/tmp and pull it back verifying SHA-256.
    let tmp_dir = std::env::temp_dir().join(format!("adbdeck_live_{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let local_src = tmp_dir.join("smoke_4m.bin");
    let local_dst = tmp_dir.join("smoke_4m_pulled.bin");
    let size = 4 * 1024 * 1024usize;
    let data: Vec<u8> = (0..size).map(|i| ((i * 73 + 19) & 0xFF) as u8).collect();
    fs::write(&local_src, &data).unwrap();
    let src_hash = local_sha256(&local_src).unwrap();
    let remote_tmp = format!("/data/local/tmp/adbdeck_smoke_{}.bin", Uuid::new_v4().simple());

    let cancel = AtomicBool::new(false);
    let paused = AtomicBool::new(false);
    let t0 = std::time::Instant::now();
    let mut progress_events = 0usize;
    let pushed = sync
        .push_file(&local_src, &remote_tmp, 0o100644, 128 * 1024, &cancel, &paused, |_| {
            progress_events += 1;
        })
        .expect("live push failed");
    let push_ms = t0.elapsed().as_millis();
    assert_eq!(pushed as usize, size);
    println!("Live push 4 MiB in {push_ms} ms ({progress_events} progress callbacks)");

    let t1 = std::time::Instant::now();
    let pulled = sync
        .pull_file(&remote_tmp, &local_dst, size as u64, 128 * 1024, &cancel, &paused, |_| {})
        .expect("live pull failed");
    let pull_ms = t1.elapsed().as_millis();
    assert_eq!(pulled as usize, size);
    let dst_hash = local_sha256(&local_dst).unwrap();
    assert_eq!(src_hash, dst_hash, "SHA-256 mismatch on live roundtrip!");
    println!("Live pull 4 MiB in {pull_ms} ms — SHA-256 verified: {dst_hash}");

    sync.quit();
    // Clean up remote and local temp artifacts
    let _ = client.shell_exec(&serial, &format!("rm -f {}", shell_quote(&remote_tmp)), 1024);
    let _ = fs::remove_dir_all(&tmp_dir);
}
