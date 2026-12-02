use super::Store;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::time::{Duration, Instant};

type Event = (u32, char);
type Audit = Rc<dyn Fn(Event)>;

struct K(u32, Audit);
struct V(u32, Audit);

impl PartialEq for K {
    fn eq(&self, other: &Self) -> bool { self.0 == other.0 }
}
impl Eq for K {}
impl Hash for K {
    fn hash<H: Hasher>(&self, h: &mut H) { self.0.hash(h); }
}
impl Drop for K {
    fn drop(&mut self) { self.1((self.0, 'K')); }
}
impl Drop for V {
    fn drop(&mut self) { self.1((self.0, 'V')); }
}

#[test]
fn reclaim_in_bucket_order_after_unlock_even_if_drop_unwinds() {
    for panicking in [None, Some((11, 'K')), Some((11, 'V'))] {
        let store = Rc::new(Store::with_shards(128, 1));
        let records = Rc::new(RefCell::new(Vec::new()));
        let audit: Audit = Rc::new({
            let records = records.clone();
            let weak = Rc::downgrade(&store);
            move |event| {
                if let Some(store) = weak.upgrade() {
                    assert!(store.shards[0].0.try_write().is_some());
                }
                records.borrow_mut().push(event);
                if panicking == Some(event) {
                    panic!("intentional destructor unwind");
                }
            }
        });
        let past = Instant::now() - Duration::from_secs(1);
        for i in 0..64 {
            assert!(store.insert_until(K(i, audit.clone()), V(i, audit.clone()), past).is_none());
        }
        let expected: Vec<_> = store.shards[0].0.read().entries.iter()
            .flat_map(|r| [(r.key.0, 'K'), (r.key.0, 'V')]).collect();
        let outcome = catch_unwind(AssertUnwindSafe(|| store.sweep(1)));
        if panicking.is_none() {
            let stats = outcome.unwrap();
            assert_eq!((stats.shards, stats.examined, stats.removed), (1, 64, 64));
        } else {
            assert!(outcome.is_err());
        }
        assert_eq!(*records.borrow(), expected);
        assert_eq!(store.resident_len(), 0);
        assert_eq!(store.sweep(1).removed, 0);
    }
}
