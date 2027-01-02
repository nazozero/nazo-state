use super::*;
use crate::test_directory::Directory;
use std::{sync::mpsc, thread, time::Duration};

#[test]
fn deferred_tasks_reuse_the_worker_mailbox() {
    prepare(1);
    let pair = FIRST.take().unwrap();
    let retained = std::sync::Arc::clone(&pair.0.retained);
    FIRST.set(Some(pair));
    prepare(1);
    let (sender, mailbox) = FIRST.take().unwrap();
    assert!(std::sync::Arc::ptr_eq(&retained, &sender.retained));

    LANE.set(Some((1, sender)));
    prepare(1);
    assert!(FIRST.take().is_none());
    prepare(2);
    assert!(FIRST.take().is_some());
    drop(mailbox);
    prepare(1);
    assert!(FIRST.take().is_some());
    LANE.take();
}

fn publish(c: &Committer, id: usize) -> u64 {
    let frame = crate::journal::wrap_frame(&id.to_le_bytes());
    c.publish(1, Payload::Single(frame), 64).unwrap().0
}

#[test]
fn gather_reuses_heads_across_live_lanes_and_registration_churn() {
    for n in [32usize, 33, 48, 64, 128] {
        let dir = Directory::new();
        let c = &dir.committer();
        thread::scope(|scope| {
            let (published, results) = mpsc::channel();
            let producers: Vec<_> = (0..n)
                .map(|id| {
                    let (start, rounds) = mpsc::channel::<()>();
                    let tx = published.clone();
                    scope.spawn(move || {
                        for () in rounds {
                            if tx.send((publish(c, id), id)).is_err() {
                                break;
                            }
                        }
                        // Scoped threads may still be running TLS destructors when
                        // the scope returns. Drop the producer before testing pruning.
                        LANE.take();
                    });
                    start
                })
                .collect();

            // Keep all mailboxes live, but rotate the active set after warmup.
            let mut storage = None;
            for round in 0..=100 {
                let count = if round == 0 { n } else { 8 };
                for offset in 0..count {
                    producers[(round + offset) % n].send(()).unwrap();
                }
                let mut tickets: Vec<_> = (0..count)
                    .map(|_| results.recv_timeout(Duration::from_secs(10)).unwrap())
                    .collect();
                tickets.sort_unstable();
                let mut state = c.state.lock();
                assert_eq!(state.lanes.len(), n);
                let limit = c.issued();
                assert_eq!(limit - state.next_ticket, count as u64);
                state.gather(limit);
                assert_eq!(state.next_ticket, limit);
                assert_eq!(state.pending.len(), count);
                for (payload, (_, id)) in state.pending.iter().zip(tickets) {
                    assert!(payload.frames()[0].ends_with(&id.to_le_bytes()));
                }
                state.pending.clear();
                c.release_bytes(&mut state);
                assert_eq!(c.ingress.bytes.load(Ordering::Relaxed), 0);
                HEADS.with_borrow(|heads| {
                    assert!(heads.capacity() >= n);
                    let current = (heads.as_ptr(), heads.capacity());
                    assert_eq!(*storage.get_or_insert(current), current);
                });
            }
        });

        // The next registration can prune every abandoned mailbox.
        let ticket = publish(c, n);
        {
            let mut state = c.state.lock();
            assert_eq!(state.lanes.len(), 1);
            state.gather(ticket);
            assert_eq!(state.next_ticket, ticket);
            assert_eq!(state.pending.len(), 1);
            state.pending.clear();
            c.release_bytes(&mut state);
        }
        c.fence();
        assert!(
            c.publish(
                1,
                Payload::Single(crate::journal::wrap_frame(b"fenced")),
                64
            )
            .is_err()
        );
    }
}

#[test]
fn gather_stops_at_a_gap_and_follows_page_links() {
    let dir = Directory::new();
    let c = &dir.committer();
    thread::scope(|scope| {
        let (reserved, paused) = mpsc::channel();
        let (resume, go) = mpsc::channel();
        scope.spawn(move || {
            PAUSE.set(Some((reserved, go)));
            publish(c, 0);
        });
        paused.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(publish(c, 1), 2);
        {
            let mut state = c.state.lock();
            state.gather(c.issued());
            assert_eq!(state.next_ticket, 0);
            assert!(state.pending.is_empty());
        }
        resume.send(()).unwrap();
    });
    // Cross a full page in each lane before the missing prefix is collected.
    thread::scope(|scope| {
        for id in 0..4 {
            scope.spawn(move || {
                for _ in 0..=SLOTS {
                    publish(c, id);
                }
            });
        }
    });
    let mut state = c.state.lock();
    state.gather(c.issued());
    assert_eq!(state.next_ticket, c.issued());
    assert_eq!(state.pending.len(), 2 + 4 * (SLOTS + 1));
    assert!(state.pending[0].frames()[0].ends_with(&0usize.to_le_bytes()));
    assert!(state.pending[1].frames()[0].ends_with(&1usize.to_le_bytes()));
}
