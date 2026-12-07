use nazo_state::PersistentStore;
use std::{
    env, fs,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
fn probe<const SYNC: bool>(phase: &str) {
    if phase == "seed" {
        drop(nazo_state::DurableStore::open_with_shards("db", 4).unwrap());
    }
    let db = PersistentStore::<SYNC>::open_with_shards("db", 4).unwrap();
    match phase {
        "seed" => {
            db.put(b"initial", b"v", None).unwrap();
            db.put(b"deleted", b"old", None).unwrap();
            db.durability_barrier().unwrap()
        }
        "verify" => {
            for (k, v) in [
                (b"initial".as_slice(), Some(b"v".as_slice())),
                (b"a", Some(b"first")),
                (b"b", Some(b"second")),
                (b"deleted", None),
            ] {
                db.read(k, |x| assert_eq!(x, v)).unwrap()
            }
        }
        "probe" => {
            fs::write("armed", []).unwrap();
            thread::scope(|s| {
                let first = s.spawn(|| db.checkpoint());
                let t = Instant::now();
                while !Path::new("reached").exists() {
                    assert!(t.elapsed() < Duration::from_secs(5));
                    thread::sleep(Duration::from_millis(1))
                }
                let (started, rx1) = mpsc::channel();
                let (done, rx2) = mpsc::channel();
                let other = &db;
                s.spawn(move || {
                    started.send(()).unwrap();
                    done.send(other.checkpoint()).unwrap();
                });
                rx1.recv().unwrap();
                assert!(rx2.recv_timeout(Duration::from_millis(20)).is_err());
                db.replace_many_owned(vec![
                    (b"a".to_vec(), b"first".to_vec()),
                    (b"b".to_vec(), b"second".to_vec()),
                ])
                .unwrap();
                assert_eq!(
                    db.remove(b"deleted").unwrap().as_deref(),
                    Some(b"old".as_slice())
                );
                db.durability_barrier().unwrap();
                fs::write("acked", []).unwrap();
                if env::var_os("KILL_AT_ACK").is_some() {
                    loop {
                        thread::sleep(Duration::from_secs(1))
                    }
                }
                fs::write("release", []).unwrap();
                let expect = env::var_os("EIO_AT_CLEANUP").is_some();
                assert_eq!(first.join().unwrap().is_err(), expect);
                assert_eq!(
                    rx2.recv_timeout(Duration::from_secs(3)).unwrap().is_err(),
                    expect
                );
                assert_eq!(db.read(b"x", |_| ()).is_err(), expect);
            })
        }
        _ => unreachable!(),
    }
}
fn main() {
    let a = env::args().collect::<Vec<_>>();
    if a[1] == "sync" {
        probe::<true>(&a[2]);
    } else {
        probe::<false>(&a[2]);
    }
}
