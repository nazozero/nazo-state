// Evidence-only consumer of public APIs. Compile against the frozen core rlib.
use nazo_state::{Change, Store};
use std::borrow::Borrow;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    mpsc,
};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Route(u8);
impl Hasher for Route {
    fn write(&mut self, bytes: &[u8]) {
        self.0 = bytes[0];
    }
    fn finish(&self) -> u64 {
        u64::from(self.0) << 32 | u64::from(self.0)
    }
}

type Snapshot = [Option<u8>; 2];
type Check = mpsc::Sender<mpsc::Sender<Snapshot>>;

#[derive(Default)]
struct State {
    first_match: AtomicUsize,
    second_panic: AtomicUsize,
    successful_drop_checks: AtomicUsize,
    enabled: AtomicBool,
}

struct Key {
    id: u8,
    state: Arc<State>,
    check_on_drop: Option<Check>,
}
impl Borrow<u8> for Key {
    fn borrow(&self) -> &u8 {
        &self.id
    }
}
impl Hash for Key {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.id.hash(h);
    }
}
impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        if self.state.enabled.load(SeqCst)
            && self.id == other.id
            && self.check_on_drop.is_none()
            && other.check_on_drop.is_some()
        {
            match self.id {
                1 => {
                    self.state.first_match.fetch_add(1, SeqCst);
                }
                2 => {
                    assert_eq!(self.state.first_match.load(SeqCst), 1);
                    self.state.second_panic.fetch_add(1, SeqCst);
                    panic!("second resident key equality");
                }
                _ => unreachable!(),
            }
        }
        self.id == other.id
    }
}
impl Eq for Key {}
impl Drop for Key {
    fn drop(&mut self) {
        if let Some(check) = &self.check_on_drop {
            // Use another thread for the probe. A locked Destructor would time
            // out and record a failure without causing a double panic.
            let (tx, rx) = mpsc::channel();
            if check.send(tx).is_ok()
                && rx.recv_timeout(Duration::from_secs(5)) == Ok([Some(11), Some(22)])
            {
                self.state.successful_drop_checks.fetch_add(1, SeqCst);
            }
        }
    }
}

fn main() {
    let db = Arc::new(Store::with_hasher_and_shards(
        0,
        4,
        BuildHasherDefault::<Route>::default(),
    ));
    let state = Arc::new(State::default());
    let key = |id, check_on_drop| Key {
        id,
        check_on_drop,
        state: Arc::clone(&state),
    };
    let t = Instant::now();
    let deadlines = [t + Duration::from_secs(3600), t + Duration::from_secs(7200)];
    db.insert_until(key(1, None), 11, deadlines[0]);
    db.insert_until(key(2, None), 22, deadlines[1]);
    let (check, queue) = mpsc::channel::<mpsc::Sender<Snapshot>>();
    let watcher = std::thread::spawn({
        let db = Arc::clone(&db);
        move || {
            for reply in queue {
                let values = db
                    .read_many_dyn(&[&1u8, &2], |v| [v[0].copied(), v[1].copied()])
                    .unwrap();
                let _ = reply.send(values);
            }
        }
    });
    state.enabled.store(true, SeqCst);
    let error = catch_unwind(AssertUnwindSafe(|| {
        db.remove_many_owned(vec![
            key(1, Some(check.clone())),
            key(2, Some(check.clone())),
        ])
    }))
    .expect_err("second resident comparison should panic");
    assert_eq!(
        error.downcast_ref::<&str>(),
        Some(&"second resident key equality")
    );
    state.enabled.store(false, SeqCst);
    drop(check);
    watcher.join().unwrap();
    assert_eq!(state.first_match.load(SeqCst), 1);
    assert_eq!(state.second_panic.load(SeqCst), 1);
    assert_eq!(state.successful_drop_checks.load(SeqCst), 2);
    assert_eq!(db.resident_len(), 2);
    let after = db
        .transaction([key(1, None), key(2, None)], |entries| {
            (
                [Change::Keep, Change::Keep],
                entries.map(|e| e.map(|r| (*r.value, r.expires_at))),
            )
        })
        .unwrap();
    assert_eq!(
        after,
        [
            Some((11, Some(deadlines[0]))),
            Some((22, Some(deadlines[1])))
        ]
    );
    println!(
        r#"{{"first_resident_matches":1,"second_resident_panics":1,"input_drops_observing_both_values_on_another_thread":2,"resident_count":2,"values":[11,22],"both_exact_original_deadlines":true}}"#
    );
}
