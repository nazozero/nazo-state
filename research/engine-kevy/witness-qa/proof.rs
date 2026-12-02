use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{fs, thread};

#[derive(Serialize)]
#[serde(transparent)]
struct Value(u64);
static DECODED: AtomicUsize = AtomicUsize::new(0);
impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        DECODED.fetch_add(1, Relaxed);
        u64::deserialize(d).map(Value)
    }
}

type Store = DurableStore<u64, Value>;
const A: u64 = 17;
const B: u64 = 19;
const C: u64 = 23;
const OLD: u64 = 90;

fn open(path: &Path) -> io::Result<Store> {
    Store::open_partitioned_with_shards(path, 256)
}
fn put(store: &Store, k: u64, v: u64) {
    store.insert(k, Value(v)).unwrap();
}
fn see(store: &Store, k: u64) -> Option<u64> {
    store.read(&k, |v| v.map(|x| x.0)).unwrap()
}
fn follow(store: &Store, source: u64, dest: u64, expected: u64) {
    store
        .transaction([source, dest], |rows| {
            let seen = rows[0].as_ref().unwrap().value.0;
            assert_eq!(seen, expected);
            ([Change::Keep, Change::set(Value(seen + 1))], ())
        })
        .unwrap();
}
fn mark(path: &Path, file: &str, data: &str) {
    fs::write(path.join(file), data.as_bytes()).unwrap();
}
fn wait(path: &Path, file: &str) {
    let timeout = Instant::now() + Duration::from_secs(12);
    while fs::metadata(path.join(file)).map_or(true, |m| m.len() == 0) {
        assert!(Instant::now() < timeout, "did not reach {file}");
        thread::sleep(Duration::from_millis(1));
    }
}

// Verify disjoint data shards under this instance's real random mapping using
// only the public API. The first completing read is witnessed before release.
fn independent_key(store: &Store) -> u64 {
    thread::scope(|s| {
        let (lock_tx, lock_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        s.spawn(move || {
            store
                .update(A, |_| {
                    lock_tx.send(()).unwrap();
                    release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                    (Change::Keep, ())
                })
                .unwrap()
        });
        lock_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let (tx, rx) = mpsc::channel();
        for key in 100..108 {
            let tx = tx.clone();
            s.spawn(move || {
                assert_eq!(see(store, key), None);
                let _ = tx.send(key);
            });
        }
        let ready = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        release_tx.send(()).unwrap();
        ready
    })
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = PathBuf::from(args.next().unwrap());
    let phase = args.next().unwrap();
    if phase == "read" {
        let extra = args.next().map(|s| s.parse().unwrap()).unwrap_or(100);
        match open(&path) {
            Ok(d) => {
                let values = [A, B, C, OLD, extra].map(|k| see(&d, k));
                println!(
                    "{}",
                    json!({"ok":true,"values":values,"decoded":DECODED.load(Relaxed)})
                );
            }
            Err(e) => println!(
                "{}",
                json!({"ok":false,"kind":format!("{:?}",e.kind()),
                "error":e.to_string(),"decoded":DECODED.load(Relaxed)})
            ),
        }
        return;
    }
    let store = open(&path).unwrap();
    match phase.as_str() {
        "prefix" => {
            put(&store, OLD, 70);
            store.checkpoint().unwrap();
        }
        "pair" | "refork" => {
            let value = if phase == "pair" { 10 } else { 40 };
            put(&store, A, value);
            thread::scope(|s| s.spawn(|| follow(&store, A, B, value)).join().unwrap());
            println!("{}", json!({"acks":[[A,value],[B,value+1]]}));
        }
        "resume" => {
            follow(&store, B, C, 11);
            println!("{}", json!({"ack":[C,12]}));
        }
        "two" => {
            put(&store, A, 40);
            put(&store, C, 42);
        }
        "middle" => {
            for key in [A, B, C] {
                put(&store, key, key + 1);
            }
            println!("{}", json!({"ack_middle":true}));
        }
        "gap" => {
            let key = independent_key(&store);
            mark(&path, "audit-key", &key.to_string());
            mark(&path, "audit-armed", "armed");
            thread::scope(|s| {
                s.spawn(|| put(&store, A, 10));
                wait(&path, "audit-event");
                s.spawn(|| {
                    put(&store, key, 55);
                    assert_eq!(see(&store, key), Some(55));
                    mark(&path, "audit-ack", "B verified after success");
                });
            });
            panic!("parent must kill partial writer before it resumes");
        }
        "cut" => {
            put(&store, A, 10);
            thread::scope(|s| s.spawn(|| follow(&store, A, B, 10)).join().unwrap());
            put(&store, OLD, 71);
            mark(&path, "audit-armed", "old history acknowledged");
            store.checkpoint().unwrap();
            panic!("parent must kill at the checkpoint boundary");
        }
        "cut_resume" => {
            assert_eq!(
                [A, B, C, OLD].map(|k| see(&store, k)),
                [Some(10), Some(11), None, Some(71)]
            );
            follow(&store, B, C, 11);
            thread::scope(|s| s.spawn(|| follow(&store, C, B, 12)).join().unwrap());
            println!("{}", json!({"acks":[[C,12],[B,13]]}));
        }
        _ => panic!("unexpected phase {phase}"),
    }
}
