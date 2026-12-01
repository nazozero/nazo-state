use super::DurableStore;
use crate::Change;
use serde::{Deserialize, Serialize, Serializer};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Serialize, Deserialize)]
struct Native {
    #[serde(serialize_with = "serialize_id")]
    id: u64,
    #[serde(skip)]
    block: Option<(mpsc::Sender<()>, std::sync::Mutex<mpsc::Receiver<()>>)>,
}
fn serialize_id<S: Serializer>(id: &u64, serializer: S) -> Result<S::Ok, S::Error> {
    if *id == u64::MAX {
        return Err(serde::ser::Error::custom("controlled refusal"));
    }
    serializer.serialize_u64(*id)
}
impl Drop for Native {
    fn drop(&mut self) {
        if let Some((entered, release)) = self.block.take() {
            let _ = entered.send(());
            // Even a failed assertion or unavailable reader releases the writer.
            let _ = release
                .into_inner()
                .unwrap()
                .recv_timeout(Duration::from_secs(5));
        }
    }
}

#[test]
fn public_reader_during_rejected_value_destruction() {
    let path = std::env::temp_dir().join(format!("nazo-tx-reader-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let store = DurableStore::<u64, Native>::open_with_shards(&path, 4).unwrap();
    // The test only uses internal probes to select distinct shards before measurement.
    let shard = |key| {
        store
            .transaction([key], |_| {
                let id = store
                    .inner
                    .shards
                    .iter()
                    .position(|s| s.0.try_read().is_none())
                    .unwrap();
                ([Change::Keep], id)
            })
            .unwrap()
    };
    let first = shard(0);
    let b = (1..4096).find(|&k| shard(k) != first).unwrap();
    let second = shard(b);
    let c = (1..4096)
        .find(|&k| {
            let p = shard(k);
            p != first && p != second
        })
        .unwrap();
    for key in [0, b, c] {
        store
            .insert(
                key,
                Native {
                    id: key,
                    block: None,
                },
            )
            .unwrap();
    }
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (other_tx, other_rx) = mpsc::channel();
    let (affected_tx, affected_rx) = mpsc::channel();
    let state = &store;
    let timeout = Duration::from_secs(2);
    let before_release = std::thread::scope(|s| {
        let writer = s.spawn(move || {
            let rejected = Native {
                id: u64::MAX,
                block: Some((entered_tx, std::sync::Mutex::new(release_rx))),
            };
            state
                .transaction([0, b], |_| ([Change::set(rejected), Change::Delete], ()))
                .is_err()
        });
        entered_rx.recv_timeout(timeout).unwrap();
        let reader = s.spawn(move || {
            other_tx
                .send(state.read(&c, |v| v.unwrap().id).unwrap())
                .unwrap();
            affected_tx
                .send(state.read(&b, |v| v.unwrap().id).unwrap())
                .unwrap();
        });
        assert_eq!(other_rx.recv_timeout(timeout).unwrap(), c);
        let early = affected_rx.recv_timeout(Duration::from_millis(500)).ok();
        release_tx.send(()).unwrap();
        let value = early.unwrap_or_else(|| affected_rx.recv_timeout(timeout).unwrap());
        assert_eq!(value, b);
        reader.join().unwrap();
        assert!(writer.join().unwrap());
        early.is_some()
    });
    assert_eq!(store.read(&0, |v| v.unwrap().id).unwrap(), 0);
    drop(store);
    let reopened = DurableStore::<u64, Native>::open_with_shards(&path, 4).unwrap();
    assert_eq!(reopened.read(&b, |v| v.unwrap().id).unwrap(), b);
    drop(reopened);
    std::fs::remove_dir_all(path).unwrap();
    println!(
        "disjoint_read_before_release=true declared_read_before_release={before_release} declared_read_eventually=true writer_rejected=true"
    );
    let expected = std::env::var("NAZO_EXPECT_REJECTED_MASK").unwrap() == "3";
    assert_eq!(before_release, expected);
}
