//! Independent focused review of frame rejection and exact origin under collisions.
#[allow(dead_code)]
#[path = "../prototype/src/lifecycle.rs"]
mod lifecycle;

use lifecycle::{Replay, ReplayError, ReplayOp};
use std::cell::Cell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

#[derive(Eq, PartialEq, Debug)]
struct Key(u8);
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        0_u8.hash(state);
    }
}

#[derive(Debug)]
struct Payload {
    value: u64,
    dropped: Rc<Cell<usize>>,
}
impl Drop for Payload {
    fn drop(&mut self) {
        self.dropped.set(self.dropped.get() + 1);
    }
}

fn main() {
    let dropped = Rc::new(Cell::new(0));
    let put = |key, value, deadline| ReplayOp::Put {
        key: Key(key),
        payload: Payload {
            value,
            dropped: Rc::clone(&dropped),
        },
        deadline,
    };
    let mut replay = Replay::new();
    replay
        .apply_frame(
            1,
            vec![put(1, 10, Some(10)), put(2, 20, None), put(3, 30, None)],
        )
        .unwrap();
    assert_eq!(
        replay.apply_frame(
            2,
            vec![
                ReplayOp::Delete { key: Key(2) },
                put(4, 99, None),
                ReplayOp::Renew {
                    key: Key(1),
                    incarnation: 777,
                    deadline: None
                },
            ]
        ),
        Err(ReplayError::WrongIncarnation)
    );
    assert_eq!(replay.last_transaction(), 1);
    assert_eq!(replay.resident(&Key(2)).unwrap().payload.value, 20);
    assert!(replay.resident(&Key(4)).is_none());
    assert_eq!(
        dropped.get(),
        1,
        "only rejected incoming payload is dropped"
    );
    replay
        .apply_frame(
            2,
            vec![
                ReplayOp::Delete { key: Key(2) },
                put(4, 40, None),
                ReplayOp::Renew {
                    key: Key(1),
                    incarnation: 1,
                    deadline: Some(20),
                },
            ],
        )
        .unwrap();
    assert_eq!(replay.resident(&Key(1)).unwrap().incarnation, 1);
    assert_eq!(replay.resident(&Key(4)).unwrap().incarnation, 2);
    assert_eq!(dropped.get(), 2);
    assert_eq!(
        replay.apply_frame(3, vec![put(5, 50, None), put(5, 51, None)]),
        Err(ReplayError::DuplicateKey)
    );
    assert_eq!(replay.last_transaction(), 2);
    assert_eq!(dropped.get(), 4);
    let mut values: Vec<_> = replay
        .into_live(15)
        .map(|(key, resident)| (key.0, resident.payload.value))
        .collect();
    values.sort_unstable();
    assert_eq!(values, [(1, 10), (3, 30), (4, 40)]);
    assert_eq!(
        dropped.get(),
        7,
        "every owned payload drops once, including rejected inputs"
    );

    let mut shadow = Replay::new();
    shadow
        .apply_frame(
            1,
            vec![ReplayOp::Put {
                key: Key(1),
                payload: 5,
                deadline: None,
            }],
        )
        .unwrap();
    shadow
        .apply_frame(
            u64::MAX,
            vec![ReplayOp::Put {
                key: Key(1),
                payload: 8,
                deadline: Some(9),
            }],
        )
        .unwrap();
    assert_eq!(
        shadow.apply_frame(0, vec![]),
        Err(ReplayError::NonIncreasingTransaction)
    );
    assert_eq!(
        shadow.into_live(9).count(),
        0,
        "expired newest payload must shadow older immortality"
    );
    println!(
        "{{\"independent_fixtures\":2,\"forced_hash_collisions\":true,\"non_clone_payload_drop_checks\":true,\"passed\":true}}"
    );
}
