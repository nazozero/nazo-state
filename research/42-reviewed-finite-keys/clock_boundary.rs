// Public API witness for the legal timing difference when key equality crosses a deadline.
// Run as an example with expected observation "eager" or "lazy"; this is not a benchmark.
use nazo_state::{Change, Store};
use std::cell::Cell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Probe {
    armed: Cell<Option<Instant>>,
    comparison: Cell<Option<(Instant, Instant)>>,
}

struct Key {
    id: u8,
    probe: Rc<Probe>,
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        if self.id == other.id {
            if let Some(deadline) = self.probe.armed.take() {
                let entered = Instant::now();
                while let Some(wait) = deadline.checked_duration_since(Instant::now()) {
                    std::thread::sleep(wait);
                }
                self.probe.comparison.set(Some((entered, Instant::now())));
            }
            true
        } else {
            false
        }
    }
}
impl Eq for Key {}
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

fn main() {
    let expected = std::env::args().nth(1).expect("expected eager or lazy");
    let expected_live = match expected.as_str() {
        "eager" => true,
        "lazy" => false,
        _ => panic!("expected eager or lazy"),
    };
    let probe = Rc::new(Probe::default());
    let key = |id| Key {
        id,
        probe: Rc::clone(&probe),
    };
    let store = Store::with_shards(2, 1);
    let deadline = Instant::now() + Duration::from_millis(250);
    store.insert_until(key(0), 7, deadline);
    store.insert_until(key(1), 9, deadline);
    probe.armed.set(Some(deadline));
    let observed = store
        .transaction([key(1), key(0)], |entries| {
            (
                [Change::Keep, Change::Keep],
                entries.map(|entry| entry.map(|r| *r.value)),
            )
        })
        .unwrap();
    let (entered, left) = probe
        .comparison
        .get()
        .expect("no matching resident compared");
    assert!(
        entered < deadline && left >= deadline,
        "deadline crossing was not qualified"
    );
    assert_eq!(
        observed,
        if expected_live {
            [Some(9), Some(7)]
        } else {
            [None, None]
        }
    );
    println!(
        "{expected} observation={observed:?} eq_enter_before_deadline_us={} eq_exit_after_deadline_us={}",
        deadline.duration_since(entered).as_micros(),
        left.duration_since(deadline).as_micros()
    );
}
