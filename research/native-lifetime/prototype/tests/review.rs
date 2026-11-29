use native_lifetime_research::{Change, Domain};
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

// Deliberately neither Clone nor Copy, with actual owned native storage.
struct Native {
    id: usize,
    storage: Box<[u8]>,
    drops: Arc<Vec<AtomicUsize>>,
    panic_once: Option<Arc<AtomicBool>>,
}

impl Native {
    fn new(id: usize, drops: &Arc<Vec<AtomicUsize>>) -> Self {
        Self {
            id,
            storage: vec![id as u8; 257].into_boxed_slice(),
            drops: Arc::clone(drops),
            panic_once: None,
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        assert_eq!(self.drops[self.id].fetch_add(1, SeqCst), 0);
        if self
            .panic_once
            .as_ref()
            .is_some_and(|p| p.swap(false, SeqCst))
        {
            panic!("independent superseded private value panic");
        }
    }
}

struct Key {
    id: u64,
    fail_hash: Arc<AtomicBool>,
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Key {}

impl Hash for Key {
    fn hash<H: Hasher>(&self, h: &mut H) {
        assert!(!self.fail_hash.swap(false, SeqCst), "user hash panic");
        // Every different exact key collides.
        0_u8.hash(h);
    }
}

fn key(id: u64) -> Key {
    Key {
        id,
        fail_hash: Arc::new(AtomicBool::new(false)),
    }
}

fn counts(n: usize) -> Arc<Vec<AtomicUsize>> {
    Arc::new((0..n).map(|_| AtomicUsize::new(0)).collect())
}

#[test]
fn user_hash_panic_after_a_private_allocation_cannot_publish_or_lose_owners() {
    let drops = counts(4);
    let domain = Domain::new(vec![(key(0), Native::new(0, &drops))], 2);
    {
        let mut observer = domain.participant(0);
        let mut writer = domain.participant(1);
        let held = observer.get(&key(0)).unwrap();
        let old_address = held.storage.as_ptr();
        let failing = Key {
            id: 99,
            fail_hash: Arc::new(AtomicBool::new(true)),
        };
        let result = catch_unwind(AssertUnwindSafe(|| {
            writer.snapshot().commit(vec![
                Change::Put(key(1), Native::new(1, &drops)),
                Change::Put(failing, Native::new(2, &drops)),
            ])
        }));
        assert!(result.is_err());
        assert_eq!(drops[0].load(SeqCst), 0);
        assert_eq!(drops[1].load(SeqCst), 1);
        assert_eq!(drops[2].load(SeqCst), 1);
        assert_eq!(held.storage.as_ptr(), old_address);
        {
            let snapshot = writer.snapshot();
            assert_eq!(snapshot.len(), 1);
            assert!(snapshot.get(&key(1)).is_none());
            assert_eq!(snapshot.get(&key(0)).unwrap().storage.as_ptr(), old_address);
        }
        // Both the participant slot and the inherited native owner survived
        // unwinding. Replacement can proceed while the projected guard stays.
        writer
            .snapshot()
            .try_replace(key(0), Native::new(3, &drops))
            .unwrap();
        let mut collector = domain.collector();
        collector.collect();
        assert_eq!(held.storage.as_ptr(), old_address);
        assert_eq!(drops[0].load(SeqCst), 0);
        drop(held);
        collector.collect();
        assert_eq!(drops[0].load(SeqCst), 1);
    }
    drop(domain);
    assert!(drops.iter().all(|count| count.load(SeqCst) == 1));
}

#[test]
fn superseded_private_destructor_panic_is_precommit_even_with_a_live_root() {
    let drops = counts(3);
    let domain = Domain::new(vec![(0_u64, Native::new(0, &drops))], 2);
    {
        let mut reader = domain.participant(0);
        let mut writer = domain.participant(1);
        let old = reader.snapshot();
        let old_address = old.get(&0).unwrap().storage.as_ptr();
        let mut first = Native::new(1, &drops);
        first.panic_once = Some(Arc::new(AtomicBool::new(true)));
        let result = catch_unwind(AssertUnwindSafe(|| {
            writer.snapshot().commit(vec![
                Change::Put(0, first),
                Change::Put(0, Native::new(2, &drops)),
            ])
        }));
        assert!(result.is_err());
        assert_eq!(drops[0].load(SeqCst), 0);
        assert_eq!(drops[1].load(SeqCst), 1);
        assert_eq!(drops[2].load(SeqCst), 1);
        assert_eq!(
            writer.snapshot().get(&0).unwrap().storage.as_ptr(),
            old_address
        );
        writer.snapshot().try_remove(0).unwrap();
        let mut collector = domain.collector();
        collector.collect();
        // A full Root retains all original query rights after the removal.
        assert_eq!(old.get(&0).unwrap().storage.as_ptr(), old_address);
        assert_eq!(drops[0].load(SeqCst), 0);
        drop(old);
        collector.collect();
        assert_eq!(drops[0].load(SeqCst), 1);
    }
    drop(domain);
    assert!(drops.iter().all(|count| count.load(SeqCst) == 1));
}
