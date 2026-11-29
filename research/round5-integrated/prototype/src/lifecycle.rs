//! Replay the payload-origin/lifecycle projection before materializing native values.
//!
//! A caller supplies only complete, authenticated transaction frames in strictly
//! increasing `tx_id` order. `P` can be owned bytes or a stable log-offset handle;
//! replay never decodes or clones it. Deadlines are absolute caller-defined ticks.
//! Expiry filtering is deliberately postponed until the complete replay finishes:
//! a successful renewal can retain a payload whose original deadline has passed.
//!
//! This is an in-memory replay kernel, not a journal, durability protocol or
//! concurrent store. Hash/Eq and payload/key destructors must not panic. Allocation
//! failure follows Rust's allocator policy. The caller authenticates framing and
//! checks that each renewal was legal when the original transaction executed.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::hash::Hash;

/// One operation in a complete, already committed transaction frame.
#[derive(Debug)]
pub enum ReplayOp<K, P> {
    Put {
        key: K,
        payload: P,
        deadline: Option<u64>,
    },
    /// Change only the lifecycle of this exact payload incarnation.
    Renew {
        key: K,
        incarnation: u64,
        deadline: Option<u64>,
    },
    Delete {
        key: K,
    },
}

impl<K, P> ReplayOp<K, P> {
    fn key(&self) -> &K {
        match self {
            Self::Put { key, .. } | Self::Renew { key, .. } | Self::Delete { key } => key,
        }
    }
}

/// The last payload origin and final lifecycle residual for one physical key.
#[derive(Debug)]
pub struct Resident<P> {
    /// A Put's transaction ID, interpreted together with the logical key.
    pub incarnation: u64,
    pub payload: P,
    pub deadline: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayError {
    NonIncreasingTransaction,
    DuplicateKey,
    MissingIncarnation,
    WrongIncarnation,
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NonIncreasingTransaction => "transaction IDs must increase without wrap",
            Self::DuplicateKey => "a transaction names the same logical key twice",
            Self::MissingIncarnation => "renewal refers to a missing payload incarnation",
            Self::WrongIncarnation => "renewal refers to a replaced payload incarnation",
        })
    }
}

impl std::error::Error for ReplayError {}

/// A continuation-sufficient replay state; expired residents remain until finish.
#[derive(Debug)]
pub struct Replay<K, P> {
    records: HashMap<K, Resident<P>>,
    last_tx: u64,
}

impl<K, P> Default for Replay<K, P> {
    fn default() -> Self {
        Self {
            records: HashMap::new(),
            last_tx: 0,
        }
    }
}

impl<K: Eq + Hash, P> Replay<K, P> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply an entire semantic frame, or reject it with this state unchanged.
    ///
    /// Validation precedes all changes. User Hash/Eq/Drop panics and process OOM
    /// are outside this recovery API's failure-atomic contract, as documented
    /// above. No payload codec is called on this path.
    pub fn apply_frame(
        &mut self,
        tx_id: u64,
        operations: Vec<ReplayOp<K, P>>,
    ) -> Result<(), ReplayError> {
        if tx_id <= self.last_tx {
            return Err(ReplayError::NonIncreasingTransaction);
        }
        let mut keys = HashSet::with_capacity(operations.len());
        let mut puts = 0;
        for op in &operations {
            if !keys.insert(op.key()) {
                return Err(ReplayError::DuplicateKey);
            }
            match op {
                ReplayOp::Put { .. } => puts += 1,
                ReplayOp::Renew {
                    key, incarnation, ..
                } => {
                    let resident = self
                        .records
                        .get(key)
                        .ok_or(ReplayError::MissingIncarnation)?;
                    if resident.incarnation != *incarnation {
                        return Err(ReplayError::WrongIncarnation);
                    }
                }
                ReplayOp::Delete { .. } => {}
            }
        }
        drop(keys);
        // Reserve before effects; incoming keys may all be absent. The actual
        // application below cannot return a validation/codec/I/O error.
        self.records.reserve(puts);
        for op in operations {
            match op {
                ReplayOp::Put {
                    key,
                    payload,
                    deadline,
                } => {
                    self.records.insert(
                        key,
                        Resident {
                            incarnation: tx_id,
                            payload,
                            deadline,
                        },
                    );
                }
                ReplayOp::Renew { key, deadline, .. } => {
                    self.records.get_mut(&key).unwrap().deadline = deadline;
                }
                ReplayOp::Delete { key } => {
                    self.records.remove(&key);
                }
            }
        }
        self.last_tx = tx_id;
        Ok(())
    }

    pub fn last_transaction(&self) -> u64 {
        self.last_tx
    }

    pub fn resident(&self, key: &K) -> Option<&Resident<P>> {
        self.records.get(key)
    }

    /// Finish replay at one exclusive observation time; decode each yielded
    /// payload at most once in the caller. The map's arbitrary iteration order
    /// has no semantic meaning. Expired payloads are dropped without decoding.
    pub fn into_live(self, now: u64) -> impl Iterator<Item = (K, Resident<P>)> {
        self.records
            .into_iter()
            .filter(move |(_, resident)| resident.deadline.is_none_or(|d| now < d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    fn put(key: u64, value: u64, deadline: Option<u64>) -> ReplayOp<u64, u64> {
        ReplayOp::Put {
            key,
            payload: value,
            deadline,
        }
    }

    #[test]
    fn renewal_preserves_original_payload_past_its_original_deadline() {
        let mut replay = Replay::new();
        replay.apply_frame(1, vec![put(7, 90, Some(10))]).unwrap();
        // This success was decided at live time 5 by the execution layer.
        replay
            .apply_frame(
                2,
                vec![ReplayOp::Renew {
                    key: 7,
                    incarnation: 1,
                    deadline: Some(20),
                }],
            )
            .unwrap();
        let live: Vec<_> = replay.into_live(15).collect();
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].1.payload, 90);
        assert_eq!(live[0].1.incarnation, 1);
        assert_eq!(live[0].1.deadline, Some(20));
    }

    #[test]
    fn expired_replacement_never_reveals_older_payload() {
        let mut replay = Replay::new();
        replay.apply_frame(1, vec![put(7, 90, None)]).unwrap();
        replay.apply_frame(2, vec![put(7, 99, Some(10))]).unwrap();
        assert_eq!(replay.into_live(10).count(), 0);
    }

    #[test]
    fn stale_incarnation_rejects_whole_transaction_before_a_put() {
        let mut replay = Replay::new();
        replay.apply_frame(1, vec![put(7, 90, None)]).unwrap();
        replay.apply_frame(2, vec![put(7, 99, None)]).unwrap();
        let error = replay.apply_frame(
            3,
            vec![
                put(8, 5, None),
                ReplayOp::Renew {
                    key: 7,
                    incarnation: 1,
                    deadline: None,
                },
            ],
        );
        assert_eq!(error, Err(ReplayError::WrongIncarnation));
        assert!(replay.resident(&8).is_none());
        assert_eq!(replay.resident(&7).unwrap().payload, 99);
        assert_eq!(replay.last_transaction(), 2);
    }

    #[test]
    fn deleted_origin_cannot_be_renewed_and_duplicate_keys_are_rejected() {
        let mut replay = Replay::new();
        replay.apply_frame(1, vec![put(7, 90, None)]).unwrap();
        replay
            .apply_frame(2, vec![ReplayOp::Delete { key: 7 }])
            .unwrap();
        assert_eq!(
            replay.apply_frame(
                3,
                vec![ReplayOp::Renew {
                    key: 7,
                    incarnation: 1,
                    deadline: None,
                }],
            ),
            Err(ReplayError::MissingIncarnation)
        );
        assert_eq!(
            replay.apply_frame(3, vec![put(7, 1, None), put(7, 2, None)]),
            Err(ReplayError::DuplicateKey)
        );
        assert_eq!(replay.last_transaction(), 2);
        assert!(replay.resident(&7).is_none());
    }

    #[test]
    fn complete_frame_prefixes_have_whole_transaction_effects() {
        // Framing/torn-write detection is an external journal obligation. This
        // checks every whole-frame prefix and semantic rejection atomicity.
        for prefix in 0..=3 {
            let mut replay = Replay::new();
            if prefix >= 1 {
                replay
                    .apply_frame(1, vec![put(1, 10, None), put(2, 20, None)])
                    .unwrap();
            }
            if prefix >= 2 {
                replay
                    .apply_frame(2, vec![put(1, 11, None), put(2, 21, None)])
                    .unwrap();
            }
            if prefix >= 3 {
                replay
                    .apply_frame(
                        3,
                        vec![ReplayOp::Delete { key: 1 }, ReplayOp::Delete { key: 2 }],
                    )
                    .unwrap();
            }
            let pair = (
                replay.resident(&1).map(|r| r.payload),
                replay.resident(&2).map(|r| r.payload),
            );
            assert_eq!(
                pair,
                match prefix {
                    0 | 3 => (None, None),
                    1 => (Some(10), Some(20)),
                    2 => (Some(11), Some(21)),
                    _ => unreachable!(),
                }
            );
        }
    }

    #[test]
    fn exhaustion_and_out_of_order_ids_do_not_wrap() {
        let mut replay = Replay::new();
        replay.apply_frame(u64::MAX, vec![put(1, 1, None)]).unwrap();
        for id in [0, 1, u64::MAX] {
            assert_eq!(
                replay.apply_frame(id, vec![put(1, 2, None)]),
                Err(ReplayError::NonIncreasingTransaction)
            );
        }
        assert_eq!(replay.resident(&1).unwrap().payload, 1);
    }

    #[test]
    fn only_final_live_payloads_are_materialized_without_clone() {
        struct Payload {
            value: u64,
            drops: Rc<Cell<usize>>,
        }
        impl Drop for Payload {
            fn drop(&mut self) {
                self.drops.set(self.drops.get() + 1);
            }
        }
        let drops = Rc::new(Cell::new(0));
        let payload = |value| Payload {
            value,
            drops: Rc::clone(&drops),
        };
        let mut replay = Replay::new();
        replay
            .apply_frame(
                1,
                vec![
                    ReplayOp::Put {
                        key: 1,
                        payload: payload(10),
                        deadline: None,
                    },
                    ReplayOp::Put {
                        key: 2,
                        payload: payload(20),
                        deadline: Some(3),
                    },
                ],
            )
            .unwrap();
        replay
            .apply_frame(
                2,
                vec![ReplayOp::Put {
                    key: 1,
                    payload: payload(11),
                    deadline: None,
                }],
            )
            .unwrap();
        let mut decodes = 0;
        let values: Vec<_> = replay
            .into_live(3)
            .map(|(_, resident)| {
                decodes += 1;
                resident.payload.value
            })
            .collect();
        assert_eq!(values, [11]);
        assert_eq!(decodes, 1);
        assert_eq!(drops.get(), 3);
    }
}
