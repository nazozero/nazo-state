//! Compare byte-range selection with the original linear sender, including
//! the deque's real append/retention lifecycle and a normal loopback sender.
use super::*;
use std::net::TcpListener;

fn assert_selection(state: &State, offset: i64, stop_after: Option<i64>) {
    let expected = state
        .backlog
        .iter()
        .filter(|(start, bytes)| *start + bytes.len() as i64 > offset)
        .filter(|(start, _)| stop_after.is_none_or(|end| *start < end))
        .cloned()
        .collect::<Vec<_>>();
    let actual = state
        .backlog_after(offset)
        .filter(|(start, _)| stop_after.is_none_or(|end| *start < end))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(
        actual.len(),
        expected.len(),
        "offset={offset}, stop={stop_after:?}"
    );
    for ((actual_at, actual_bytes), (expected_at, expected_bytes)) in actual.iter().zip(&expected) {
        assert_eq!(
            actual_at, expected_at,
            "offset={offset}, stop={stop_after:?}"
        );
        assert!(
            Arc::ptr_eq(actual_bytes, expected_bytes),
            "selection must retain the same immutable payload allocation"
        );
    }
}

fn assert_appended_order(state: &State) {
    let mut previous = None;
    for (start, bytes) in &state.backlog {
        assert!(!bytes.is_empty());
        if let Some(end) = previous {
            assert_eq!(*start, end);
        }
        previous = Some(start.checked_add(bytes.len() as i64).unwrap());
    }
    if let Some(end) = previous {
        assert_eq!(end, state.offset);
    }
}

#[test]
fn selection_matches_linear_for_empty_and_every_small_byte_boundary() {
    let empty = State::default();
    for offset in [i64::MIN, -1, 0, 1, i64::MAX] {
        for limit in [None, Some(i64::MIN), Some(0), Some(i64::MAX)] {
            assert_selection(&empty, offset, limit);
        }
    }
    for count in 1..=4 {
        for mask in 0..(1 << count) {
            let mut state = State::default();
            state.append(Vec::new());
            for index in 0..count {
                let len = if mask & (1 << index) == 0 { 1 } else { 4 };
                state.append(vec![index as u8; len]);
            }
            assert_appended_order(&state);
            for offset in -1..=state.offset + 1 {
                assert_selection(&state, offset, None);
                for limit in -1..=state.offset + 1 {
                    assert_selection(&state, offset, Some(limit));
                }
            }
        }
    }
}

#[test]
fn selection_preserves_real_eviction_and_wrapped_deque_order() {
    let mut state = State {
        backlog: VecDeque::with_capacity(4),
        ..Default::default()
    };
    let mut wrapped = false;
    for value in 0..12 {
        state.append(vec![value; BACKLOG / 3]);
        assert_appended_order(&state);
        assert!(state.backlog.len() <= 3);
        wrapped |= !state.backlog.as_slices().1.is_empty();
        let first = state.backlog.front().unwrap().0;
        let last = state.backlog.back().unwrap().0;
        for offset in [
            first - 1,
            first,
            first + 1,
            last,
            state.offset - 1,
            state.offset,
            state.offset + 1,
        ] {
            for limit in [
                None,
                Some(first),
                Some(state.offset - 1),
                Some(state.offset),
            ] {
                assert_selection(&state, offset, limit);
            }
        }
    }
    assert!(
        state.backlog.front().unwrap().0 > 0,
        "append did not evict a prefix"
    );
    assert!(
        wrapped,
        "fixture did not exercise both physical deque slices"
    );
}

#[test]
fn oversized_single_frame_and_selected_payload_survive_eviction() {
    let mut state = State::default();
    state.append(vec![b'a'; BACKLOG + 37]);
    assert_eq!(state.backlog.len(), 1);
    let selected = state.backlog_after(1).cloned().collect::<Vec<_>>();
    assert_eq!(selected.len(), 1);
    assert!(Arc::ptr_eq(&selected[0].1, &state.backlog[0].1));
    for offset in [
        0,
        1,
        BACKLOG as i64,
        state.offset - 1,
        state.offset,
        state.offset + 1,
    ] {
        assert_selection(&state, offset, None);
        assert_selection(&state, offset, Some(state.offset - 1));
    }
    state.append(vec![b'b'; 31]);
    assert_eq!(state.backlog.len(), 1);
    assert_eq!(state.backlog[0].0, (BACKLOG + 37) as i64);
    assert_appended_order(&state);
    assert_eq!(selected[0].1.len(), BACKLOG + 37);
    assert_eq!(selected[0].1.first(), Some(&b'a'));
    assert_eq!(selected[0].1.last(), Some(&b'a'));
    assert_selection(&state, state.backlog[0].0, None);
}

#[test]
fn reset_and_omitted_publications_restart_the_searchable_prefix() {
    let mut state = State::default();
    state.append(b"before reset".to_vec());
    state.reset();
    assert_eq!(state.offset, 0);
    assert!(state.backlog.is_empty());
    assert_selection(&state, 0, None);
    state.append(b"new history".to_vec());
    let before_gap = state.offset;
    let mut publication = Publications::default();
    // Uncovered publications may omit an old prefix. Ordered key effects keep
    // their separate failed/coverage rule; this fixture does not weaken it.
    publication.push(vec![b'x'; BACKLOG]);
    publication.push(b"retained publication".to_vec());
    assert_eq!(publication.omitted, BACKLOG as i64);
    assert!(!publication.failed);
    let mut payload = Vec::new();
    publication.append_to(&mut state, &mut payload);
    assert!(state.backlog.is_empty());
    assert_eq!(state.offset, before_gap + BACKLOG as i64);
    assert_eq!(payload, b"retained publication");
    state.append(payload);
    assert_appended_order(&state);
    let first = state.backlog.front().unwrap().0;
    for offset in [0, before_gap, first - 1, first, first + 1, state.offset] {
        for limit in [None, Some(before_gap), Some(first), Some(state.offset)] {
            assert_selection(&state, offset, limit);
        }
    }
}

#[test]
fn selection_keeps_full_width_offsets_without_overflow() {
    let base = i64::MAX - 128;
    let mut state = State {
        offset: base,
        ..Default::default()
    };
    for len in [1, 63, 64] {
        state.append(vec![b'x'; len]);
    }
    assert_eq!(state.offset, i64::MAX);
    assert_appended_order(&state);
    for offset in [base - 1, base, base + 1, base + 63, i64::MAX - 1, i64::MAX] {
        for limit in [
            None,
            Some(base),
            Some(base + 2),
            Some(i64::MAX - 1),
            Some(i64::MAX),
        ] {
            assert_selection(&state, offset, limit);
        }
    }
}

fn sender_peer(primary: &Primary, token: u64) -> Arc<Peer> {
    let peer = Arc::new(Peer {
        ip: b"127.0.0.1".to_vec(),
        port: 1,
        client: crate::client::Record::new(token as i64),
        online: AtomicBool::new(true),
        feedback: Mutex::new(Feedback {
            ack: None,
            last_ack: std::time::Instant::now(),
        }),
    });
    primary.replicas.lock().unwrap().insert(token, peer.clone());
    peer
}

fn sockets() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let remote = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (local, _) = listener.accept().unwrap();
    for socket in [&local, &remote] {
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
    }
    (local, remote)
}

#[test]
fn sender_preserves_partial_bytes_fixed_limit_and_acknowledgement() {
    let primary = Arc::new(Primary::default());
    let token = 17;
    let feedback = sender_peer(&primary, token);
    let mut expected = Vec::new();
    let limit;
    {
        let mut state = primary.state.lock().unwrap();
        for args in [
            vec![b"SELECT".as_slice(), b"0"],
            vec![b"SET", b"key", b"value"],
        ] {
            let mut bytes = Vec::new();
            wire(&mut bytes, &args);
            expected.extend_from_slice(&bytes);
            state.append(bytes);
        }
        limit = state.offset;
        let mut later = Vec::new();
        wire(&mut later, &[b"SET", b"later", b"excluded"]);
        state.append(later);
    }
    let offset = 3;
    let (mut local, mut remote) = sockets();
    let child = primary.clone();
    let peer = feedback.clone();
    let worker = thread::spawn(move || child.send(&mut local, token, &peer, offset, Some(limit)));
    let exchange = (|| -> io::Result<(Vec<u8>, Vec<u8>)> {
        let mut actual = vec![0; expected.len() - offset as usize];
        remote.read_exact(&mut actual)?;
        let mut ack = Vec::new();
        wire(
            &mut ack,
            &[b"REPLCONF", b"ACK", limit.to_string().as_bytes()],
        );
        remote.write_all(&ack)?;
        remote.shutdown(Shutdown::Write)?;
        let mut extra = Vec::new();
        remote.read_to_end(&mut extra)?;
        Ok((actual, extra))
    })();
    // Also release the worker before reporting an I/O/assertion failure.
    let _ = remote.shutdown(Shutdown::Both);
    let sent = worker.join();
    let acknowledged = feedback.feedback.lock().unwrap().ack;
    primary.disconnect_replicas();
    sent.unwrap().unwrap();
    let (actual, extra) = exchange.unwrap();
    assert_eq!(actual, expected[offset as usize..]);
    assert!(
        extra.is_empty(),
        "fixed-limit sender emitted a later append"
    );
    assert_eq!(acknowledged, Some(limit));
}

#[test]
fn sender_rejects_an_evicted_prefix_before_selecting_bytes() {
    let primary = Primary::default();
    let token = 23;
    let feedback = sender_peer(&primary, token);
    let first = {
        let mut state = primary.state.lock().unwrap();
        state.append(vec![b'a'; BACKLOG]);
        state.append(b"tail".to_vec());
        state.backlog.front().unwrap().0
    };
    let (mut local, remote) = sockets();
    let result = primary.send(&mut local, token, &feedback, first - 1, None);
    drop(remote);
    primary.disconnect_replicas();
    assert_eq!(result.unwrap_err().to_string(), "replica exceeded backlog");
    assert_eq!(feedback.feedback.lock().unwrap().ack, None);
}
