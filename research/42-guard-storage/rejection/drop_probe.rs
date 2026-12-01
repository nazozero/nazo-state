use super::DurableStore;
use crate::Change;
use serde::{Deserialize, Serialize, Serializer};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

type State = DurableStore<u64, Native>;

#[derive(Serialize, Deserialize)]
struct Native {
    #[serde(serialize_with = "serialize_id")]
    id: u64,
    #[serde(skip)]
    watch: Option<(Weak<State>, Arc<AtomicUsize>)>,
}

fn serialize_id<S: Serializer>(id: &u64, serializer: S) -> Result<S::Ok, S::Error> {
    if *id == u64::MAX {
        return Err(serde::ser::Error::custom("controlled encode failure"));
    }
    serializer.serialize_u64(*id)
}

impl Native {
    fn plain(id: u64) -> Self {
        Self { id, watch: None }
    }

    fn observed(id: u64, state: &Arc<State>, mask: &Arc<AtomicUsize>) -> Self {
        Self {
            id,
            watch: Some((Arc::downgrade(state), mask.clone())),
        }
    }
}

fn unlocked_mask(state: &State) -> usize {
    state
        .inner
        .shards
        .iter()
        .enumerate()
        .fold(0, |mask, (i, shard)| {
            mask | (usize::from(shard.0.try_read().is_some()) << i)
        })
}

impl Drop for Native {
    fn drop(&mut self) {
        if let Some((owner, mask)) = &self.watch {
            mask.store(unlocked_mask(&owner.upgrade().unwrap()), Ordering::Relaxed);
        }
    }
}

#[test]
fn failed_public_transaction_observes_locks_in_native_drop() {
    let path = std::env::temp_dir().join(format!("nazo-tx-rejection-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let state = Arc::new(State::open_with_shards(&path, 2).unwrap());
    // Find two different shards through real public read-only transactions.
    let other = (1..4096)
        .find(|key| {
            state
                .transaction([0, *key], |_| {
                    ([Change::Keep, Change::Keep], unlocked_mask(&state))
                })
                .unwrap()
                == 0
        })
        .unwrap();
    let keys = [0, other];
    let replaced = Arc::new(AtomicUsize::new(usize::MAX));
    let rejected = Arc::new(AtomicUsize::new(usize::MAX));
    let discarded_result = Arc::new(AtomicUsize::new(usize::MAX));
    state
        .insert(0, Native::observed(10, &state, &replaced))
        .unwrap();
    state.insert(other, Native::plain(20)).unwrap();
    let wal_len = || std::fs::metadata(path.join("state.wal")).unwrap().len();
    let before = wal_len();
    let error = state.transaction(keys, |_| {
        (
            [
                Change::set(Native::observed(u64::MAX, &state, &rejected)),
                Change::Delete,
            ],
            Native::observed(30, &state, &discarded_result),
        )
    });
    assert!(error.is_err());
    assert_eq!(wal_len(), before);
    assert_eq!(state.read(&0, |value| value.unwrap().id).unwrap(), 10);
    assert_eq!(state.read(&other, |value| value.unwrap().id).unwrap(), 20);
    assert_eq!(unlocked_mask(&state), 3);
    state
        .transaction(keys, |_| {
            ([Change::set(Native::plain(11)), Change::Keep], ())
        })
        .unwrap();
    drop(state);
    let reopened = State::open_with_shards(&path, 2).unwrap();
    assert_eq!(reopened.read(&0, |value| value.unwrap().id).unwrap(), 11);
    assert_eq!(
        reopened.read(&other, |value| value.unwrap().id).unwrap(),
        20
    );
    drop(reopened);
    std::fs::remove_dir_all(&path).unwrap();

    let rejected = rejected.load(Ordering::Relaxed);
    let discarded = discarded_result.load(Ordering::Relaxed);
    let replaced = replaced.load(Ordering::Relaxed);
    println!(
        "unlocked_shard_masks rejected_value={rejected} discarded_result={discarded} successful_replacement={replaced} shards=2"
    );
    let expect: usize =
        std::env::var("NAZO_EXPECT_REJECTED_MASK").map_or(3, |s| s.parse().unwrap());
    assert_eq!((rejected, discarded, replaced), (expect, expect, 3));
}
