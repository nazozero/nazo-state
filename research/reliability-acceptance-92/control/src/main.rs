use nazo_state::{Change, PersistentStore, WrittenPrefix};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::io::{BufRead, Write};
use std::os::unix::fs::MetadataExt;
use std::sync::atomic::{AtomicU64, Ordering};

// Observe the ordinary secure hasher for fault-test shard selection only.
// No prehashed API or performance measurement uses this diagnostic key.
static LAST_HASH: AtomicU64 = AtomicU64::new(0);
#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
struct Key(u64);
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
        LAST_HASH.store(state.finish(), Ordering::Relaxed);
    }
}
fn emit(name: &str, value: u64, extra: u64) {
    let tid = unsafe { libc::syscall(libc::SYS_gettid) };
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) }, 0);
    let mut out = std::io::stdout().lock();
    writeln!(out, "{{\"event\":\"{name}\",\"tid\":{tid},\"value\":{value},\"extra\":{extra},\"ns\":{}}}", ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64).unwrap();
    out.flush().unwrap();
}
fn main() {
    if std::env::var("CONTRACT").as_deref() == Ok("sync") {
        run::<true>(|_| None);
    } else {
        run::<false>(|s| Some(s.written_prefix().unwrap()));
    }
}
fn run<const SYNC: bool>(capture: fn(&PersistentStore<Key, Vec<u8>, SYNC>) -> Option<WrittenPrefix<'_>>) {
    let args: Vec<_> = std::env::args().collect();
    let path = &args[1];
    let state = PersistentStore::<Key, Vec<u8>, SYNC>::open(path).unwrap();
    if args.get(2).is_some_and(|a| a == "verify") {
        let a = args[3].parse().unwrap();
        let b = args[4].parse().unwrap();
        let expected = args[5].parse::<u8>().unwrap();
        state.read_many_dyn(&[&Key(a), &Key(b)], |v| {
            assert_eq!(v[0].unwrap(), &vec![expected; 64]);
            assert_eq!(v[1].unwrap(), &vec![expected; 64]);
        }).unwrap();
        emit("verified", expected as u64, 0);
        return;
    }
    let mut picked = Vec::new();
    for k in 0..1024 {
        state.read(&Key(k), |_| ()).unwrap();
        let shard = (LAST_HASH.load(Ordering::Relaxed) >> 32) & 255;
        if picked.iter().all(|(_, s)| *s != shard) { picked.push((Key(k), shard)); }
        if picked.len() == 3 { break; }
    }
    assert_eq!(picked.len(), 3);
    let (a, b, cold) = (picked[0].0, picked[1].0, picked[2].0);
    state.transaction([a,b], |_| ([Change::set(vec![1;64]), Change::set(vec![1;64])], ())).unwrap();
    state.insert(cold, vec![9;64]).unwrap();
    state.durability_barrier().unwrap();
    for (i,(key,shard)) in picked.iter().enumerate() { emit(&format!("key{i}"), key.0, *shard); }
    let old_prefix = capture(&state);
    emit("ready", old_prefix.map_or(0, |p| p.sequence()), std::fs::metadata(format!("{path}/state.wal")).unwrap().ino());
    std::thread::scope(|scope| {
        for line in std::io::stdin().lock().lines() {
            let line = line.unwrap();
            let mut args = line.split_whitespace();
            let name = args.next().unwrap().to_owned();
            if name == "capture" {
                emit("capture", capture(&state).map_or(0, |p| p.sequence()), 0);
                continue;
            }
            if name == "finish" { break; }
            let n = args.next().map(|v| v.parse::<u8>().unwrap()).unwrap_or(0);
            let s = &state;
            let receipt = if name == "oldbarrier" { old_prefix } else if name.starts_with("barrier") { capture(s) } else { None };
            scope.spawn(move || {
                emit(&format!("{name}-start"), receipt.map_or(0, |p| p.sequence()), 0);
                if name.starts_with("put") {
                    s.transaction([a,b], |_| ([Change::set(vec![n;64]), Change::set(vec![n;64])], ())).unwrap();
                    emit(&format!("{name}-done"), capture(s).map_or(0, |p| p.sequence()), n as u64);
                } else if name.contains("barrier") {
                    let p = receipt.unwrap(); p.sync().unwrap();
                    emit(&format!("{name}-done"), p.sequence(), 0);
                } else if name == "checkpoint" {
                    s.checkpoint().unwrap();
                    emit("checkpoint-done", capture(s).map_or(0, |p| p.sequence()), std::fs::metadata(format!("{path}/state.wal")).unwrap().ino());
                } else if name == "read" {
                    let (x,y) = s.read_many_dyn(&[&a,&b], |v| (v[0].unwrap()[0],v[1].unwrap()[0])).unwrap();
                    emit("read-done", x as u64, y as u64);
                } else if name == "cold" {
                    emit("cold-done", s.read(&cold, |v| v.unwrap()[0] as u64).unwrap(), 0);
                } else { panic!("unsupported control command"); }
            });
        }
    });
    emit("finished", capture(&state).map_or(0, |p| p.sequence()), 0);
}
