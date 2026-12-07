mod hybrid;
use kevy_embedded::{AppendFsync, Config as KevyConfig, Store};
use nazo_shard_persistence::{Config, Engine, WriteError};
use nazo_state::WriteStore;
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
    sync::Barrier,
    thread,
    time::Instant,
};

const N: usize = 8;
enum Db {
    Drain(Engine),
    Whole(WriteStore<Vec<u8>, Vec<u8>>),
    Written(Vec<WriteStore<Vec<u8>, Vec<u8>>>),
    Hybrid(hybrid::Shards),
    Kevy(Store),
}
fn open(arm: &str, dir: &Path) -> Db {
    match arm {
        "drain" => Db::Drain(
            Engine::open(
                dir,
                Config {
                    shards: N,
                    snapshot_wal_bytes: 1 << 40,
                    ..Default::default()
                },
            )
            .unwrap(),
        ),
        "whole" => Db::Whole(WriteStore::open_with_shards(dir, N).unwrap()),
        "written" => Db::Written(
            (0..N)
                .map(|i| WriteStore::open_with_shards(dir.join(format!("s-{i}")), 1).unwrap())
                .collect(),
        ),
        "direct" | "stage" => Db::Hybrid(hybrid::Shards::open(dir, N, arm == "stage").unwrap()),
        "kevy" => Db::Kevy(
            Store::open(
                KevyConfig::default()
                    .with_shards(N)
                    .with_persist(dir.to_owned())
                    .with_appendfsync(AppendFsync::No)
                    .with_auto_aof_rewrite_disabled()
                    .with_ttl_reaper_manual(),
            )
            .unwrap(),
        ),
        _ => panic!("unknown arm"),
    }
}
impl Db {
    fn put(&self, k: Vec<u8>, v: Vec<u8>) {
        match self {
            Self::Drain(d) => {
                let i = d.shard_for(&k);
                match d.try_put(k, v) {
                    Ok(()) => (),
                    Err(WriteError::Full) => panic!("unexpected queue pressure"),
                    Err(e) => panic!("{e}"),
                };
                d.drain_shard(i).unwrap();
            }
            Self::Whole(d) => {
                d.insert(k, v).unwrap();
            }
            Self::Written(d) => {
                d[hybrid::shard(&k, N)].insert(k, v).unwrap();
            }
            Self::Hybrid(d) => d.write(k, Some(v)).unwrap(),
            Self::Kevy(d) => assert!(d.set(&k, &v).unwrap()),
        }
    }
    fn delete(&self, k: Vec<u8>) {
        match self {
            Self::Drain(d) => {
                let i = d.shard_for(&k);
                d.try_delete(k).unwrap();
                d.drain_shard(i).unwrap();
            }
            Self::Whole(d) => {
                d.remove(k).unwrap();
            }
            Self::Written(d) => {
                d[hybrid::shard(&k, N)].remove(k).unwrap();
            }
            Self::Hybrid(d) => d.write(k, None).unwrap(),
            Self::Kevy(d) => {
                d.del(&[&k]).unwrap();
            }
        }
    }
    fn read(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>)) {
        match self {
            Self::Drain(d) => d.read(k, f),
            Self::Whole(d) => d.read(k, |v| f(v.map(Vec::as_slice))).unwrap(),
            Self::Written(d) => d[hybrid::shard(k, N)]
                .read(k, |v| f(v.map(Vec::as_slice)))
                .unwrap(),
            Self::Hybrid(d) => d.read(k, f).unwrap(),
            Self::Kevy(d) => d.get_with(k, f).unwrap(),
        }
    }
    fn sync(&self) {
        match self {
            Self::Drain(d) => {
                for i in 0..N {
                    d.flush_shard(i).unwrap();
                }
            }
            Self::Whole(d) => d.sync().unwrap(),
            Self::Written(d) => {
                for s in d {
                    s.sync().unwrap();
                }
            }
            Self::Hybrid(d) => d.barrier().unwrap(),
            Self::Kevy(d) => d.fsync_aof().unwrap(),
        }
    }
    fn close(self) {
        if let Self::Drain(d) = self {
            d.close().unwrap()
        }
    }
}
fn key(i: usize) -> Vec<u8> {
    (i as u64)
        .wrapping_mul(0x9e3779b97f4a7c15)
        .to_le_bytes()
        .to_vec()
}
fn value(i: usize, seq: usize, size: usize) -> Vec<u8> {
    let mut v = vec![((seq + i) % 251) as u8; size];
    v[..8].copy_from_slice(&(seq as u64).to_le_bytes());
    v
}
fn io_counter(name: &str) -> u64 {
    fs::read_to_string("/proc/self/io")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix(name))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}
fn main() {
    let a: Vec<_> = env::args().collect();
    let (arm, dir, cmd) = (&a[1], Path::new(&a[2]), a[3].as_str());
    let w: usize = a[4].parse().unwrap();
    let size: usize = a[5].parse().unwrap();
    let steps: usize = a[6].parse().unwrap();
    let reads: usize = a[7].parse().unwrap();
    let nkeys = 256.max(w);
    let db = open(arm, dir);
    let read_at = |t: usize| t % 100 < reads;
    let idx = |t: usize, j: usize| j + w * (t % (nkeys / w));
    let verify = |db: &Db| {
        let mut last = vec![0; nkeys];
        for j in 0..w {
            for t in 0..steps {
                if !read_at(t) {
                    last[idx(t, j)] = t + 1;
                }
            }
        }
        for (i, &s) in last.iter().enumerate() {
            db.read(&key(i), |got| {
                assert_eq!(got, Some(value(i, s, size).as_slice()))
            });
        }
    };
    if cmd == "verify" {
        verify(&db);
        db.read(b"removed", |got| assert!(got.is_none()));
        db.close();
        return;
    }
    if cmd == "open" {
        db.close();
        return;
    }
    for i in 0..nkeys {
        db.put(key(i), value(i, 0, size));
    }
    db.put(b"removed".to_vec(), vec![10]);
    db.delete(b"removed".to_vec());
    db.sync();
    let start = Instant::now();
    let ready = Barrier::new(w);
    let writes = io_counter("syscw:");
    let bytes = io_counter("write_bytes:");
    let mut samples = thread::scope(|sc| {
        let jobs = (0..w)
            .map(|j| {
                let db = &db;
                let ready = &ready;
                sc.spawn(move || {
                    ready.wait();
                    let mut lat = Vec::with_capacity(steps);
                    for t in 0..steps {
                        let i = idx(t, j);
                        let st = Instant::now();
                        if read_at(t) {
                            db.read(&key(i), |got| {
                                assert_eq!(got.unwrap().len(), size);
                            });
                        } else {
                            db.put(key(i), value(i, t + 1, size));
                        }
                        lat.push(st.elapsed().as_nanos() as u64);
                    }
                    lat
                })
            })
            .collect::<Vec<_>>();
        jobs.into_iter()
            .flat_map(|j| j.join().unwrap())
            .collect::<Vec<_>>()
    });
    let ops_ns = start.elapsed().as_nanos();
    if cmd == "kill" {
        println!("ACK");
        io::stdout().flush().unwrap();
        loop {
            thread::park();
        }
    }
    db.sync();
    let total_ns = start.elapsed().as_nanos();
    let calls = io_counter("syscw:") - writes;
    let kernel = io_counter("write_bytes:") - bytes;
    samples.sort_unstable();
    println!(
        "{} {} {} {} {} {} {} {} {}",
        w * steps,
        ops_ns,
        total_ns,
        total_ns - ops_ns,
        samples[(samples.len() - 1) * 99 / 100],
        samples[(samples.len() - 1) * 999 / 1000],
        calls,
        kernel,
        reads
    );
    verify(&db);
    db.close();
}
