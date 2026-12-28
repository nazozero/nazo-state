#![cfg(feature = "persistence")]
//! Regression tests for Opt5R-V2 on-demand parallel WAL recovery, Online Checkpoint,
//! metadata preservation (`no_evict`, TTL/Renew, native types), truncation/corruption,
//! cross-slab large frames, and process crash recovery.
use nazo_state::{Change, MemoryIntrospection, PersistentStore, native::Native};
use std::{
    fs::{self, OpenOptions},
    io::{Seek, SeekFrom, Write},
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "nazo-parallel-rec-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn get_val(store: &PersistentStore<false>, k: &[u8]) -> Option<Vec<u8>> {
    store.read(k, |v| v.map(|b| b.to_vec())).unwrap()
}

fn make_val(idx: u64, ver: u64, len: usize) -> Vec<u8> {
    let mut v = vec![((idx ^ ver) & 0x7f) as u8 | 0x20; len];
    if len >= 16 {
        v[..8].copy_from_slice(&idx.to_le_bytes());
        v[8..16].copy_from_slice(&ver.to_le_bytes());
    }
    v
}

/// 1. Parallel (>= 16 MiB, 8 shards) vs serial (1 shard) recovery equivalence
///    across overwrites, deletes, multi-key transactions, TTL/Renew, no_evict,
///    and native Set/Hash collections.
#[test]
fn parallel_and_serial_recovery_are_equivalent() {
    let dir = TempDir::new("equiv");
    {
        let store = PersistentStore::<false>::open_with_shards(&dir.0, 8).unwrap();
        // Exceed 16 MiB WAL threshold so parallel recovery activates on multi-shard reopen.
        for i in 0..180_000u64 {
            let k = format!("k-{i:06}");
            store.put(k.as_bytes(), &make_val(i, 1, 64), None).unwrap();
        }
        // Overwrites & deletes
        for i in 0..1_000u64 {
            let k = format!("k-{i:06}");
            store.put(k.as_bytes(), &make_val(i, 2, 64), None).unwrap();
        }
        store
            .update_borrowed(b"k-000500", |_| (Change::Delete, ()))
            .unwrap();
        // Multi-key atomic transaction
        store
            .transaction([b"tx-a".as_slice(), b"tx-b".as_slice()], |_| {
                (
                    [
                        Change::Put {
                            value: b"alpha".to_vec(),
                            expires_at: None,
                        },
                        Change::Put {
                            value: b"beta".to_vec(),
                            expires_at: None,
                        },
                    ],
                    (),
                )
            })
            .unwrap();
        // Live TTL, expired TTL, and TTL renewal
        let far = Instant::now() + Duration::from_secs(3600);
        let short = Instant::now() + Duration::from_millis(25);
        store.put(b"ttl-live", b"alive", Some(far)).unwrap();
        store.put(b"ttl-dead", b"gone", Some(short)).unwrap();
        store.put(b"ttl-renew", b"revived", Some(far)).unwrap();
        let native = Native::new(&store);
        assert!(native.expire(b"ttl-renew", 7200).unwrap());

        // no_evict: false -> true (kept across overwrite) and true -> false (cleared)
        native.set_no_evict(b"k-000010", true).unwrap();
        store.put(b"k-000010", &make_val(10, 3, 64), None).unwrap();
        native.set_no_evict(b"k-000011", true).unwrap();
        native.set_no_evict(b"k-000011", false).unwrap();

        // Native SetDelta & HashDelta (mid-WAL serial fallback)
        native.sadd(b"myset", &[b"a", b"b", b"c"]).unwrap();
        native.srem(b"myset", &[b"b"]).unwrap();
        native.hset(b"myhash", b"f1", b"v1").unwrap();
        native.hset(b"myhash", b"f2", b"v2").unwrap();
        native.zadd(b"myz", b"member", 3.5).unwrap();
        native.lpush(b"myl", &[b"a", b"b"]).unwrap();
        native.lpop(b"myl").unwrap();
        store.sync().unwrap();
    }
    assert!(fs::metadata(dir.0.join("state.wal")).unwrap().len() >= 16 * 1024 * 1024);
    std::thread::sleep(Duration::from_millis(50));

    // Reopen with 1 shard (forced serial) vs 8 shards (parallel path) on identical WAL copies.
    let serial_dir = TempDir::new("equiv-serial");
    fs::copy(dir.0.join("state.wal"), serial_dir.0.join("state.wal")).unwrap();
    let serial = PersistentStore::<false>::open_with_shards(&serial_dir.0, 1).unwrap();
    let parallel = PersistentStore::<false>::open_with_shards(&dir.0, 8).unwrap();

    assert_eq!(
        serial.resident_len().unwrap(),
        parallel.resident_len().unwrap()
    );
    let sn = Native::new(&serial);
    let pn = Native::new(&parallel);
    for i in 0..180_000u64 {
        let k = format!("k-{i:06}");
        assert_eq!(
            get_val(&serial, k.as_bytes()),
            get_val(&parallel, k.as_bytes())
        );
    }
    assert_eq!(get_val(&parallel, b"k-000500"), None);
    assert_eq!(
        get_val(&parallel, b"tx-a").as_deref(),
        Some(b"alpha".as_slice())
    );
    assert_eq!(
        get_val(&parallel, b"tx-b").as_deref(),
        Some(b"beta".as_slice())
    );
    assert_eq!(
        get_val(&parallel, b"ttl-live").as_deref(),
        Some(b"alive".as_slice())
    );
    assert_eq!(get_val(&parallel, b"ttl-dead"), None);
    assert_eq!(
        get_val(&parallel, b"ttl-renew").as_deref(),
        Some(b"revived".as_slice())
    );
    for db in [&sn, &pn] {
        assert_eq!(db.zscore(b"myz", b"member").unwrap(), Some(3.5));
        assert_eq!(
            db.lindex(b"myl", 0).unwrap().as_deref(),
            Some(b"a".as_slice())
        );
        assert!(db.ttl(b"ttl-renew").unwrap() > 3600);
    }
    assert_eq!(sn.no_evict(b"k-000010").unwrap(), Some(true));
    assert_eq!(pn.no_evict(b"k-000010").unwrap(), Some(true));
    assert_eq!(sn.no_evict(b"k-000011").unwrap(), Some(false));
    assert_eq!(pn.no_evict(b"k-000011").unwrap(), Some(false));
    assert_eq!(pn.scard(b"myset").unwrap(), 2);
    assert!(pn.sismember(b"myset", b"a").unwrap());
    assert!(!pn.sismember(b"myset", b"b").unwrap());
    assert!(pn.sismember(b"myset", b"c").unwrap());
    assert_eq!(
        pn.hget(b"myhash", b"f1").unwrap().as_deref(),
        Some(b"v1".as_slice())
    );
    assert_eq!(
        pn.hget(b"myhash", b"f2").unwrap().as_deref(),
        Some(b"v2".as_slice())
    );
}

/// 2. Cross-slab oversized frames (5 MiB & 64 MiB > 4 MiB slab) with mixed small frames
///    before, between, and after. Verifies bounded-slab streaming fallback and exact data.
#[test]
fn parallel_recovery_cross_slab_large_frame() {
    let dir = TempDir::new("cross-slab");
    let big_5m = vec![0xA5u8; 5 * 1024 * 1024];
    let big_64m = vec![0x5Au8; 64 * 1024 * 1024];
    {
        let store = PersistentStore::<false>::open_with_shards(&dir.0, 8).unwrap();
        for i in 0..180_000u64 {
            let k = format!("pre-{i:06}");
            store.put(k.as_bytes(), &make_val(i, 1, 64), None).unwrap();
        }
        store.put(b"huge-5m", &big_5m, None).unwrap();
        for i in 0..1_000u64 {
            let k = format!("mid-{i:05}");
            store.put(k.as_bytes(), &make_val(i, 2, 64), None).unwrap();
        }
        store.put(b"huge-64m", &big_64m, None).unwrap();
        for i in 0..2_000u64 {
            let k = format!("post-{i:05}");
            store.put(k.as_bytes(), &make_val(i, 3, 64), None).unwrap();
        }
        store.sync().unwrap();
    }
    let reopened = PersistentStore::<false>::open_with_shards(&dir.0, 8).unwrap();
    assert_eq!(reopened.resident_len().unwrap(), 183_002);
    assert_eq!(
        get_val(&reopened, b"pre-000000").as_deref(),
        Some(make_val(0, 1, 64).as_slice())
    );
    assert_eq!(
        get_val(&reopened, b"pre-179999").as_deref(),
        Some(make_val(179_999, 1, 64).as_slice())
    );
    assert_eq!(
        get_val(&reopened, b"huge-5m").as_deref(),
        Some(big_5m.as_slice())
    );
    assert_eq!(
        get_val(&reopened, b"mid-00999").as_deref(),
        Some(make_val(999, 2, 64).as_slice())
    );
    assert_eq!(
        get_val(&reopened, b"huge-64m").as_deref(),
        Some(big_64m.as_slice())
    );
    assert_eq!(
        get_val(&reopened, b"post-01999").as_deref(),
        Some(make_val(1_999, 3, 64).as_slice())
    );
}

/// 3. Truncated tail (clean prefix recovery) and mid-WAL CRC corruption (strict error).
#[test]
fn parallel_recovery_truncated_and_corrupted_wal() {
    let dir = TempDir::new("trunc-corrupt");
    {
        let store = PersistentStore::<false>::open_with_shards(&dir.0, 8).unwrap();
        for i in 0..180_000u64 {
            let k = format!("tc-{i:06}");
            store.put(k.as_bytes(), &make_val(i, 1, 64), None).unwrap();
        }
        store.sync().unwrap();
    }
    let wal_path = dir.0.join("state.wal");
    let orig = fs::read(&wal_path).unwrap();
    assert!(orig.len() >= 16 * 1024 * 1024);

    // 3a. Truncate last 17 bytes -> clean prefix recovery up to key 179_998.
    fs::write(&wal_path, &orig[..orig.len() - 17]).unwrap();
    {
        let reopened = PersistentStore::<false>::open_with_shards(&dir.0, 8).unwrap();
        assert_eq!(reopened.resident_len().unwrap(), 179_999);
        assert_eq!(
            get_val(&reopened, b"tc-179998").as_deref(),
            Some(make_val(179_998, 1, 64).as_slice())
        );
        assert_eq!(get_val(&reopened, b"tc-179999"), None);
    }

    // 3b. Restore and corrupt mid-WAL bytes -> must fail with checksum error.
    fs::write(&wal_path, &orig).unwrap();
    {
        let mut f = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&wal_path)
            .unwrap();
        f.seek(SeekFrom::Start((orig.len() / 2) as u64)).unwrap();
        f.write_all(&[0xFF, 0x00, 0xFF, 0x00]).unwrap();
    }
    assert!(PersistentStore::<false>::open_with_shards(&dir.0, 8).is_err());
}

/// 4. Online Checkpoint + post-checkpoint WAL recovery (verifying snapshot + tail WAL).
#[test]
fn parallel_recovery_online_checkpoint_and_tail_wal() {
    let dir = TempDir::new("checkpoint");
    let payload_bytes;
    {
        let store = PersistentStore::<false>::open_with_shards(&dir.0, 8).unwrap();
        for i in 0..50_000u64 {
            let k = format!("cp-{i:06}");
            store.put(k.as_bytes(), &make_val(i, 1, 64), None).unwrap();
        }
        let api = Native::new(&store);
        for i in 0u32..512 {
            let field = i.to_be_bytes();
            api.hset(b"h", &field, b"value").unwrap();
            api.zadd(b"z", &field, f64::from(i)).unwrap();
            api.lpush(b"l", &[&field]).unwrap();
        }
        for key in [b"h", b"z", b"l"] {
            api.set_no_evict(key, true).unwrap();
            api.pexpire(key, 3_600_000).unwrap();
        }
        store.checkpoint().unwrap();
        api.hset(b"h", b"tail", b"new").unwrap();
        api.zadd(b"z", b"tail", 9.0).unwrap();
        api.lpush(b"l", &[b"tail"]).unwrap();
        for i in 0..60_000u64 {
            let idx = i % 50_000;
            let ver = if i < 50_000 { 2 } else { 3 };
            let k = format!("cp-{idx:06}");
            store
                .put(k.as_bytes(), &make_val(idx, ver, 64), None)
                .unwrap();
        }
        store.sync().unwrap();
        payload_bytes = store.memory_usage().unwrap().payload_bytes;
    }
    let reopened = PersistentStore::<false>::open_with_shards(&dir.0, 8).unwrap();
    assert_eq!(
        reopened.memory_usage().unwrap().payload_bytes,
        payload_bytes
    );
    assert_eq!(reopened.resident_len().unwrap(), 50_003);
    let api = Native::new(&reopened);
    assert_eq!(
        api.hget(b"h", b"tail").unwrap().as_deref(),
        Some(b"new".as_slice())
    );
    assert_eq!(api.zscore(b"z", b"tail").unwrap(), Some(9.0));
    assert_eq!(
        api.lindex(b"l", 0).unwrap().as_deref(),
        Some(b"tail".as_slice())
    );
    for key in [b"h", b"z", b"l"] {
        assert_eq!(api.no_evict(key).unwrap(), Some(true));
        assert!(api.ttl(key).unwrap() > 0);
    }
    for idx in 0..50_000u64 {
        let ver = if idx < 10_000 { 3 } else { 2 };
        let k = format!("cp-{idx:06}");
        assert_eq!(
            get_val(&reopened, k.as_bytes()).as_deref(),
            Some(make_val(idx, ver, 64).as_slice())
        );
    }
}

/// 5. Subprocess SIGKILL crash recovery over a > 16 MiB WAL (Linux/Unix).
#[cfg(unix)]
#[test]
fn parallel_recovery_survives_sigkill() {
    if let Ok(target) = std::env::var("NAZO_SIGKILL_CHILD_DIR") {
        let store = PersistentStore::<false>::open_with_shards(&target, 8).unwrap();
        for i in 0..180_000u64 {
            let k = format!("sk-{i:06}");
            store.put(k.as_bytes(), &make_val(i, 1, 64), None).unwrap();
        }
        // OS-write acknowledged (WriteStore::put); do NOT drop cleanly — exit abruptly via SIGKILL.
        std::process::Command::new("kill")
            .args(["-9", &std::process::id().to_string()])
            .status()
            .unwrap();
        unreachable!();
    }
    let dir = TempDir::new("sigkill");
    let exe = std::env::current_exe().unwrap();
    let status = std::process::Command::new(exe)
        .args([
            "--exact",
            "parallel_recovery_survives_sigkill",
            "--nocapture",
        ])
        .env("NAZO_SIGKILL_CHILD_DIR", &dir.0)
        .status()
        .unwrap();
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(
        status.signal(),
        Some(9),
        "child must be terminated by SIGKILL (signal 9), got {status:?}"
    );

    let reopened = PersistentStore::<false>::open_with_shards(&dir.0, 8).unwrap();
    assert_eq!(reopened.resident_len().unwrap(), 180_000);
    for i in 0..180_000u64 {
        let k = format!("sk-{i:06}");
        assert_eq!(
            get_val(&reopened, k.as_bytes()).as_deref(),
            Some(make_val(i, 1, 64).as_slice())
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn parallel_recovery_truncates_incomplete_frame_larger_than_u32() {
    let dir = TempDir::new("wide-tail");
    let path = dir.0.join("state.wal");
    let open = || PersistentStore::<false>::open_with_shards(&dir.0, 4);
    {
        let db = open().unwrap();
        db.put(b"live", b"value", None).unwrap();
        db.durability_barrier().unwrap();
    }
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    let end = file.metadata().unwrap().len();
    let length = 1u64 << 32;
    file.write_all(&length.to_le_bytes()).unwrap();
    file.write_all(&(!length).to_le_bytes()).unwrap();
    file.write_all(&[0; 4]).unwrap();
    // Sparse extension leaves exactly 4 GiB after the eight-byte WAL magic.
    file.set_len(length + 8).unwrap();
    drop(file);
    assert_eq!(get_val(&open().unwrap(), b"live").unwrap(), b"value");
    assert_eq!(fs::metadata(path).unwrap().len(), end);
}
