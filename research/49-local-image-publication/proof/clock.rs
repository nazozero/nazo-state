use nazo_state::DurableStore;
use serde::{Deserialize, Serialize, Serializer};
use std::sync::{Arc, Barrier, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

unsafe extern "C" {
    fn nazo_probe_clock(phase: u32);
}
static ARMED: AtomicBool = AtomicBool::new(false);
static GATE: OnceLock<Barrier> = OnceLock::new();

#[derive(Deserialize)]
struct Value(u32);
impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if ARMED.swap(false, Ordering::AcqRel) {
            let gate = GATE.get().unwrap();
            gate.wait();
            gate.wait();
        }
        self.0.serialize(serializer)
    }
}

const KEYS: u32 = 128;
fn count(store: &DurableStore<u32, Value>) -> u32 {
    (0..KEYS).filter(|i| store.read(i, |v| v.is_some_and(|v| v.0 == *i)).unwrap()).count() as u32
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let dir = &args[1];
    let negative = args.get(2).is_some_and(|a| a == "mutant");
    let expected = |ns| UNIX_EPOCH + Duration::new(1_700_000_000, ns);
    let start = Instant::now();
    assert_eq!(SystemTime::now(), expected(0));
    let deadline = start + Duration::from_nanos(10_000);
    let store = Arc::new(DurableStore::<u32, Value>::open_with_shards(dir, 16).unwrap());
    for i in 0..KEYS {
        store.insert_until(i, Value(i), deadline).unwrap();
    }
    assert_eq!(count(&store), KEYS);
    let gate = GATE.get_or_init(|| Barrier::new(2));
    ARMED.store(true, Ordering::Release);
    let checkpoint = {
        let store = store.clone();
        std::thread::spawn(move || store.checkpoint().unwrap())
    };
    gate.wait();
    unsafe { nazo_probe_clock(1) };
    assert_eq!(SystemTime::now(), expected(9999));
    assert_eq!(Instant::now() - start, Duration::from_nanos(10002));
    let sweep = {
        let store = store.clone();
        let started = Arc::new(Barrier::new(2));
        let ready = started.clone();
        let worker = std::thread::spawn(move || {
            ready.wait();
            store.sweep(16).unwrap().removed
        });
        started.wait();
        worker
    };
    gate.wait();
    checkpoint.join().unwrap();
    assert_eq!(sweep.join().unwrap(), KEYS as usize);
    assert_eq!(count(&store), 0);
    drop(store);

    let live = {
        let reopened = DurableStore::<u32, Value>::open_with_shards(dir, 32).unwrap();
        count(&reopened)
    };
    if negative {
        assert!(0 < live && live < KEYS);
    } else {
        assert_eq!(live, KEYS);
    }
    unsafe { nazo_probe_clock(2) };
    assert_eq!(SystemTime::now(), expected(10000));
    let at_deadline = count(&DurableStore::<u32, Value>::open_with_shards(dir, 8).unwrap());
    assert_eq!(at_deadline, 0);
    println!("{{\"keys\":{KEYS},\"swept\":{KEYS},\"visible_before_close\":0,\"reopen_1ns_before_utc\":{live},\"reopen_at_utc\":{at_deadline}}}");
}
