//! Native ownership and forward progress while overlapping durable puts finish.
#![cfg(all(target_os = "linux", feature = "persistence"))]
struct TestDir(std::path::PathBuf);
impl TestDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "nazo-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
mod progress {
    use super::TestDir;
    use nazo_state::DurableStore;
    use serde::{Deserialize, Serialize, Serializer};
    use std::{
        sync::{
            Arc, Barrier, Condvar, Mutex,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };
    #[derive(Deserialize)]
    struct V(u64);
    static ARMED: AtomicBool = AtomicBool::new(false);
    static PREP: AtomicUsize = AtomicUsize::new(0);
    static W: Mutex<(bool, bool)> = Mutex::new((false, false));
    static CV: Condvar = Condvar::new();
    impl Serialize for V {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            if ARMED.load(Ordering::Acquire) {
                PREP.fetch_add(1, Ordering::Release);
            }
            s.serialize_u64(self.0)
        }
    }
    impl Drop for V {
        fn drop(&mut self) {
            if self.0 == 0 && ARMED.load(Ordering::Acquire) {
                let (mut g, t) = CV
                    .wait_timeout_while(W.lock().unwrap(), Duration::from_secs(5), |g| !g.0)
                    .unwrap();
                g.1 = t.timed_out() && !g.0;
            }
        }
    }
    #[test]
    fn expired_drop_allows_an_overlapping_caller_to_return() {
        let dir = TestDir::new("overlap-drop");
        let s = Arc::new(DurableStore::<u64, V>::open_with_shards(&dir.0, 1).unwrap());
        s.insert_until(7, V(0), Instant::now() + Duration::from_millis(45))
            .unwrap();
        thread::sleep(Duration::from_millis(80));
        ARMED.store(true, Ordering::Release);
        let held = Barrier::new(2);
        let release = Barrier::new(2);
        let started = Barrier::new(3);
        thread::scope(|scope| {
            scope.spawn(|| {
                s.read(&123, |_| {
                    held.wait();
                    release.wait()
                })
                .unwrap()
            });
            held.wait();
            for id in [1, 2] {
                let (s, b) = (&s, &started);
                scope.spawn(move || {
                    b.wait();
                    if let Some(old) = s.insert(7, V(id)).unwrap() {
                        assert_ne!(old.0, id);
                        assert_ne!(old.0, 0);
                        let mut g = W.lock().unwrap();
                        g.0 = true;
                        CV.notify_all();
                    }
                });
            }
            started.wait();
            let t = Instant::now();
            while PREP.load(Ordering::Acquire) < 2 && t.elapsed() < Duration::from_millis(350) {
                thread::sleep(Duration::from_millis(1));
            }
            release.wait();
        });
        assert!(
            !W.lock().unwrap().1,
            "the previous value blocked another acknowledged caller"
        );
    }
}
mod ownership {
    use super::TestDir;
    use nazo_state::DurableStore;
    use serde::{Deserialize, Serialize};
    use std::{
        hash::{Hash, Hasher},
        sync::{
            Arc, Barrier, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        time::{Duration, Instant},
    };
    #[derive(Serialize, Deserialize)]
    struct K(u64, u64);
    impl Hash for K {
        fn hash<H: Hasher>(&self, h: &mut H) {
            0u8.hash(h)
        }
    }
    impl PartialEq for K {
        fn eq(&self, other: &Self) -> bool {
            self.0 == other.0
        }
    }
    impl Eq for K {}
    static FREED: AtomicUsize = AtomicUsize::new(0);
    #[derive(Serialize, Deserialize)]
    struct V(Box<u64>);
    impl Drop for V {
        fn drop(&mut self) {
            FREED.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn ptr(v: &V) -> usize {
        &*v.0 as *const u64 as usize
    }
    #[test]
    fn colliding_keys_preserve_owned_predecessors_across_checkpoints() {
        let dir = TestDir::new("overlap-owned");
        let dir = &dir.0;
        let s = Arc::new(DurableStore::<K, V>::open_with_shards(dir, 8).unwrap());
        s.insert_until(
            K(1, 999),
            V(Box::new(9999)),
            Instant::now() - Duration::from_secs(1),
        )
        .unwrap();
        let mut which = Vec::new();
        let mut values: Vec<Vec<V>> = (0..4).map(|_| Vec::new()).collect();
        for i in 0..258 {
            let v = V(Box::new(i as u64));
            which.push(ptr(&v));
            if i < 2 {
                assert!(s.insert(K(i as u64, i as u64), v).unwrap().is_none())
            } else {
                values[(i - 2) % 4].push(v)
            }
        }
        let edges = Mutex::new(Vec::new());
        let start = Barrier::new(5);
        std::thread::scope(|sc| {
            for vs in values {
                let (s, edges, start) = (&s, &edges, &start);
                sc.spawn(move || {
                    start.wait();
                    for v in vs {
                        let id = *v.0 as usize;
                        let k = id % 2;
                        let old = s.insert(K(k as u64, id as u64), v).unwrap().unwrap();
                        edges.lock().unwrap().push((id, *old.0 as usize, ptr(&old)));
                    }
                });
            }
            start.wait();
            for _ in 0..3 {
                s.checkpoint().unwrap();
            }
        });
        let edges = edges.into_inner().unwrap();
        let mut next = vec![None; 258];
        for (new, old, address) in edges {
            assert_eq!(which[old], address);
            assert_eq!(new % 2, old % 2);
            assert!(next[old].replace(new).is_none());
        }
        let mut ends = Vec::new();
        for k in 0..2 {
            let mut at = k;
            let mut n = 0;
            while let Some(v) = next[at] {
                at = v;
                n += 1;
                assert!(n <= 128)
            }
            assert_eq!(n, 128);
            assert_eq!(
                s.read(&K(k as u64, 0), |v| v.map(|v| (*v.0 as usize, ptr(v))))
                    .unwrap(),
                Some((at, which[at]))
            );
            ends.push(at);
        }
        drop(s);
        assert_eq!(FREED.load(Ordering::Relaxed), 259);
        let db = DurableStore::<K, V>::open_with_shards(dir, 8).unwrap();
        for (k, id) in ends.iter().enumerate() {
            assert_eq!(
                db.read(&K(k as u64, 0), |v| v.map(|v| *v.0 as usize))
                    .unwrap(),
                Some(*id)
            );
        }
    }
}
mod equality_unwind {
    use super::TestDir;
    use nazo_state::DurableStore;
    use serde::{Deserialize, Serialize, Serializer};
    use std::{
        hash::{Hash, Hasher},
        panic::{AssertUnwindSafe, catch_unwind},
        sync::{
            Arc, Barrier,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        thread,
        time::{Duration, Instant},
    };
    #[derive(Deserialize)]
    struct K(u8);
    static ENCODED: AtomicUsize = AtomicUsize::new(0);
    static FAIL: AtomicUsize = AtomicUsize::new(0);
    impl Serialize for K {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            ENCODED.fetch_add(1, Ordering::Release);
            s.serialize_u8(self.0)
        }
    }
    impl Hash for K {
        fn hash<H: Hasher>(&self, h: &mut H) {
            7u8.hash(h)
        }
    }
    impl Eq for K {}
    impl PartialEq for K {
        fn eq(&self, o: &Self) -> bool {
            let edge = if self.0 == 0 { 1 } else { 2 };
            assert!(
                FAIL.compare_exchange(edge, 0, Ordering::AcqRel, Ordering::Relaxed)
                    .is_err(),
                "one injected equality panic"
            );
            u8::from(self.0 >= 250) == u8::from(o.0 >= 250)
        }
    }
    #[test]
    fn either_equality_panic_returns_other_callers_and_keeps_the_handle_live() {
        for point in [1, 2] {
            let dir = TestDir::new("eq-unwind");
            let db = Arc::new(DurableStore::<K, u64>::open_with_shards(&dir.0, 1).unwrap());
            db.insert(K(0), 0).unwrap();
            let enter = Arc::new(Barrier::new(2));
            let release = Arc::new(Barrier::new(2));
            let reader = {
                let db = db.clone();
                let e = enter.clone();
                let r = release.clone();
                thread::spawn(move || {
                    db.read(&K(0), |_| {
                        e.wait();
                        r.wait();
                    })
                    .unwrap()
                })
            };
            enter.wait();
            ENCODED.store(0, Ordering::Release);
            let (tx, rx) = mpsc::channel();
            for id in [1, 2, 3] {
                let db = db.clone();
                let tx = tx.clone();
                thread::spawn(move || {
                    let x = catch_unwind(AssertUnwindSafe(|| {
                        db.insert(K(id), u64::from(id)).unwrap()
                    }));
                    drop(db);
                    let _ = tx.send((id, x.ok()));
                });
            }
            let end = Instant::now() + Duration::from_secs(4);
            while ENCODED.load(Ordering::Acquire) < 3 && Instant::now() < end {
                thread::yield_now();
            }
            FAIL.store(point, Ordering::Release);
            release.wait();
            reader.join().unwrap();
            assert_eq!(ENCODED.load(Ordering::Acquire), 3);
            let mut outcomes = vec![];
            for _ in 0..3 {
                outcomes.push(
                    rx.recv_timeout(Duration::from_secs(4))
                        .expect("peer abandoned by coordinator"),
                );
            }
            assert_eq!(outcomes.iter().filter(|(_, x)| x.is_none()).count(), 1);
            let last = db.read(&K(0), |x| *x.unwrap()).unwrap();
            assert!(
                outcomes
                    .iter()
                    .any(|(id, x)| u64::from(*id) == last && x.is_some())
            );
            assert_eq!(db.insert(K(4), 4).unwrap(), Some(last));
            drop(db);
            let reopened = DurableStore::<K, u64>::open_with_shards(&dir.0, 1).unwrap();
            assert_eq!(reopened.read(&K(0), |v| *v.unwrap()).unwrap(), 4);
        }
    }
}
