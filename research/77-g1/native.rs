use nazo_state::{Change, Store};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(PartialEq, Eq)]
struct Key(usize);
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        0u8.hash(state);
    }
}
static MADE: AtomicUsize = AtomicUsize::new(0);
static DROPPED: AtomicUsize = AtomicUsize::new(0);
struct Value(Box<u32>);
impl Value {
    fn new(id: u32) -> Self {
        MADE.fetch_add(1, Ordering::Relaxed);
        Value(Box::new(id))
    }
}
impl Drop for Value {
    fn drop(&mut self) {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}
type Initial = (Store<Key, Value>, Instant);
fn initial() -> Initial {
    let db = Store::with_shards(0, 8);
    let later = Instant::now() + Duration::from_secs(3600);
    db.insert_until(Key(0), Value::new(80), later);
    db.insert_until(Key(1), Value::new(81), Instant::now());
    db.insert(Key(2), Value::new(82));
    (db, later)
}
fn sequences() {
    let mut cases = 0;
    for len in 0..=5 {
        for pattern in 0..4usize.pow(len) {
            let ids: Vec<_> = (0..len).map(|i| pattern / 4usize.pow(i) % 4).collect();
            let (db, later) = initial();
            let mut last = [None; 4];
            let mut inputs = Vec::new();
            for (pos, id) in ids.iter().copied().enumerate() {
                let v = Value::new(pos as u32);
                last[id] = Some((pos as u32, (&*v.0) as *const u32 as usize));
                inputs.push((Key(id), v));
            }
            db.replace_many_owned(inputs).unwrap();
            for (id, expected) in last.iter().enumerate() {
                db.update(Key(id), |e| {
                    match (expected, e) {
                        (Some((n, addr)), Some(x)) => {
                            assert_eq!(*x.value.0, *n);
                            assert_eq!((&*x.value.0) as *const u32 as usize, *addr);
                            assert!(x.expires_at.is_none());
                        }
                        (None, Some(x)) if id == 0 => assert_eq!(x.expires_at, Some(later)),
                        (None, Some(x)) if id == 2 => assert_eq!(*x.value.0, 82),
                        (None, None) if id == 1 || id == 3 => (),
                        _ => panic!("unexpected value for {id}"),
                    }
                    (Change::Keep, ())
                });
            }
            drop(db);
            let (db, _) = initial();
            let expected = usize::from(ids.contains(&0)) + usize::from(ids.contains(&2));
            assert_eq!(
                db.remove_many_owned(ids.iter().copied().map(Key).collect())
                    .unwrap(),
                expected
            );
            assert_eq!(
                db.resident_len(),
                (0..3).filter(|i| !ids.contains(i)).count()
            );
            for id in 0..4 {
                assert_eq!(
                    db.read(&Key(id), |v| v.is_some()),
                    (id == 0 || id == 2) && !ids.contains(&id)
                );
            }
            drop(db);
            assert_eq!(
                MADE.load(Ordering::Relaxed),
                DROPPED.load(Ordering::Relaxed)
            );
            cases += 1;
        }
    }
    let (db, _) = initial();
    assert!(
        db.replace_many_owned((0..65).map(|i| (Key(0), Value::new(i))).collect())
            .is_err()
    );
    assert!(
        db.remove_many_owned((0..65).map(|_| Key(0)).collect())
            .is_err()
    );
    assert_eq!(db.read(&Key(0), |v| *v.unwrap().0), 80);
    db.replace_many_owned((0..64).map(|i| (Key(i), Value::new(i as u32))).collect())
        .unwrap();
    assert_eq!(
        db.remove_many_owned((0..64).rev().map(Key).collect())
            .unwrap(),
        64
    );
    drop(db);
    assert_eq!(
        MADE.load(Ordering::Relaxed),
        DROPPED.load(Ordering::Relaxed)
    );
    println!(
        "sequences={cases} operations_each=2 inputs_0_to_5 alphabet=4 colliding=true created={} destroyed={}",
        MADE.load(Ordering::Relaxed),
        DROPPED.load(Ordering::Relaxed)
    );
}
type Gate = Arc<(Mutex<bool>, Condvar)>;
struct Paused {
    n: usize,
    wait: Option<(mpsc::SyncSender<()>, Gate)>,
}
impl Drop for Paused {
    fn drop(&mut self) {
        if let Some((tx, gate)) = self.wait.take() {
            tx.send(()).unwrap();
            let (lock, cv) = &*gate;
            let (ready, _) = cv
                .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(8), |r| !*r)
                .unwrap();
            assert!(*ready, "retirement did not unblock");
        }
    }
}
fn gate_retirement(remove: bool) {
    let db = Arc::new(Store::with_shards(0, 16));
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let (reached, notice) = mpsc::sync_channel(1);
    db.insert(
        1,
        Paused {
            n: 0,
            wait: Some((reached, gate.clone())),
        },
    );
    db.insert(2, Paused { n: 0, wait: None });
    let d = db.clone();
    let (done, end) = mpsc::sync_channel(1);
    let writer = std::thread::spawn(move || {
        if remove {
            assert_eq!(d.remove_many_owned(vec![2, 1, 1]).unwrap(), 2);
        } else {
            d.replace_many_owned(vec![
                (1, Paused { n: 1, wait: None }),
                (2, Paused { n: 1, wait: None }),
            ])
            .unwrap();
        }
        done.send(()).unwrap();
    });
    notice.recv_timeout(Duration::from_secs(5)).unwrap();
    let (send, seen) = mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        let snap = db
            .read_many_dyn(&[&1, &2], |s| [s[0].map(|x| x.n), s[1].map(|x| x.n)])
            .unwrap();
        send.send(snap).unwrap();
    });
    let result = seen.recv_timeout(Duration::from_secs(3));
    let waiting = matches!(end.try_recv(), Err(mpsc::TryRecvError::Empty));
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();
    writer.join().unwrap();
    reader.join().unwrap();
    assert!(waiting);
    assert_eq!(
        result.unwrap(),
        if remove {
            [None, None]
        } else {
            [Some(1), Some(1)]
        }
    );
    println!(
        "remove={remove} complete_state_visible_during_retirement=true method_still_waiting=true"
    );
}
fn main() {
    sequences();
    gate_retirement(false);
    gate_retirement(true);
}
