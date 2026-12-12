//! Real TCP/RDB admission at the production FINISHING and failure-resume gates.
//! This complements the real SHUTDOWN/SAVE tests: it does not claim a permanent
//! STOPPED fence, service-owner teardown, or native durability/reopen coverage.
use super::*;
use crate::engine::Memory;
use std::{net::TcpListener, panic::AssertUnwindSafe, sync::mpsc};

const GUARD: Duration = Duration::from_secs(10);
const GENERATION: u64 = 41;
const REPLID: &str = "1111111111111111111111111111111111111111";
const ACK: &[u8] = b"*3\r\n$8\r\nREPLCONF\r\n$3\r\nACK\r\n$2\r\n37\r\n";

#[derive(Debug)]
struct Observation {
    receive_error: String,
    response: Vec<u8>,
    original: Option<Vec<u8>>,
    incoming: Option<Vec<u8>>,
    replid: String,
    offset: i64,
}

fn exercise(resume_after_failure: bool) -> Observation {
    let source = Memory::new(4);
    Engine::put(
        &source,
        b"incoming",
        &nazo_state::native::encode_string(b"snapshot"),
        None,
    )
    .unwrap();
    let snapshot = Engine::command_scope(&source, |read| {
        Ok((Vec::new(), crate::rdb::snapshot(read)?))
    })
    .unwrap();
    assert!(!snapshot.is_empty());
    let db = Arc::new(Memory::new(4));
    Engine::put(
        &*db,
        b"original",
        &nazo_state::native::encode_string(b"unchanged"),
        None,
    )
    .unwrap();
    let shared = Arc::new(Waiters::default());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    shared.follower.state.lock().unwrap().upstream = Some(address);
    shared.follower.active.store(true, Ordering::Release);
    let (finished, completion) = mpsc::channel();
    let receiver_db = db.clone();
    let receiver_shared = shared.clone();
    let receiver = thread::Builder::new()
        .name("f-fullsync-admission".into())
        .spawn(move || {
            let result = receive(&*receiver_db, &receiver_shared, address, 0, 0);
            let _ = finished.send(result);
        })
        .unwrap();
    let mut peer = None;
    let mut received_completion = false;
    // Even a fixture panic must release the gate/socket and join the receiver.
    // The designated parent assertion is evaluated only after this cleanup.
    let observed = std::panic::catch_unwind(AssertUnwindSafe(|| -> io::Result<Observation> {
        let (socket, _) = listener.accept()?;
        socket.set_read_timeout(Some(GUARD))?;
        socket.set_write_timeout(Some(GUARD))?;
        peer = Some(BufReader::new(socket));
        let peer = peer.as_mut().unwrap();
        for expected in [b"PING".as_slice(), b"REPLCONF", b"REPLCONF"] {
            assert_eq!(request(peer)[0], expected);
            peer.get_mut().write_all(b"+OK\r\n")?;
        }
        assert_eq!(
            request(peer),
            [b"PSYNC".to_vec(), b"?".to_vec(), b"-1".to_vec()]
        );
        write!(
            peer.get_mut(),
            "+FULLRESYNC {REPLID} 37\r\n${}\r\n",
            snapshot.len()
        )?;
        // The full body cannot arrive before FINISHING: its final byte remains
        // owned by this controller until the real production gate has closed.
        let last = snapshot.len() - 1;
        peer.get_mut().write_all(&snapshot[..last])?;
        shared.clients.shutdown_request(GENERATION);
        shared.clients.shutdown_quiesce(&*db, GENERATION, true);
        if resume_after_failure {
            // This is exactly the admission restoration used after a failed
            // persistence shutdown. No synthetic admission flag is introduced.
            shared.clients.shutdown_resume(&*db, GENERATION, true);
        }
        peer.get_mut().write_all(&snapshot[last..])?;
        peer.get_mut().shutdown(Shutdown::Write)?;
        // A normal install emits its initial ACK before observing the real
        // upstream EOF. A rejected install returns before registration/ACK.
        let result = completion.recv_timeout(GUARD).map_err(io::Error::other)?;
        received_completion = true;
        let receive_error = match result {
            Ok(()) => "Ok".to_owned(),
            Err(error) => format!("{:?}:{}", error.kind(), error),
        };
        let (replid, offset, socket, client) = {
            let mut state = shared.follower.state.lock().unwrap();
            (
                state.replid.clone(),
                state.offset,
                state.socket.take(),
                state.client.take(),
            )
        };
        // receive has returned. Dropping its cached transport aliases lets the
        // peer observe actual EOF after every byte of its buffered ACK, if any.
        drop(socket);
        drop(client);
        let mut response = Vec::new();
        peer.read_to_end(&mut response)?;
        Ok(Observation {
            receive_error,
            response,
            original: Engine::get(&*db, b"original", |value| value.map(Vec::from))?,
            incoming: Engine::get(&*db, b"incoming", |value| value.map(Vec::from))?,
            replid,
            offset,
        })
    }));
    // Only failure cleanup promotes this fixture's private receiver. Product
    // observations above are already captured; the service gate is reopened so
    // no test panic leaves an activity or a real TCP receiver waiting forever.
    if let Some(peer) = peer.as_ref() {
        let _ = peer.get_ref().shutdown(Shutdown::Both);
    }
    let cancelled = std::panic::catch_unwind(AssertUnwindSafe(|| {
        shared.clients.shutdown_resume(&*db, GENERATION, true);
        shared.follower.configure(None)
    }));
    let completed = received_completion
        || !matches!(
            completion.recv_timeout(GUARD),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
    // A disconnected completion channel may mean a receiver panic. Join it
    // before reporting that failure, rather than abandoning a thread handle.
    // The observation guard also cannot bypass joining after socket cleanup.
    let joined = receiver.join();
    assert!(completed, "F_FULLSYNC_ADMISSION_RECEIVER_DID_NOT_EXIT");
    joined.expect("F_FULLSYNC_ADMISSION_RECEIVER_PANICKED");
    match cancelled {
        Ok(cancelled) => cancelled.expect("F_FULLSYNC_ADMISSION_CLEANUP_FAILED"),
        Err(panic) => std::panic::resume_unwind(panic),
    }
    let observed = match observed {
        Ok(observed) => observed.expect("F_FULLSYNC_ADMISSION_FIXTURE_FAILED"),
        Err(panic) => std::panic::resume_unwind(panic),
    };
    eprintln!(
        "F_FULLSYNC_ADMISSION_OBSERVATION resume_after_failure={resume_after_failure} {observed:?}"
    );
    observed
}

#[test]
fn fullsync_body_after_finishing_gate_is_rejected() {
    let observed = exercise(false);
    assert!(
        observed.receive_error == "Other:service admission is already closing"
            && observed.response.is_empty()
            && observed.original.as_deref()
                == Some(nazo_state::native::encode_string(b"unchanged").as_ref())
            && observed.incoming.is_none()
            && observed.replid.is_empty()
            && observed.offset == 0,
        "F_FULLSYNC_FINISHING_ADMISSION_BYPASSED: {observed:?}"
    );
}

#[test]
fn fullsync_body_after_failed_shutdown_resume_is_applied() {
    let observed = exercise(true);
    assert!(
        observed.receive_error.starts_with("UnexpectedEof:")
            && observed.response == ACK
            && observed.original.is_none()
            && observed.incoming.as_deref()
                == Some(nazo_state::native::encode_string(b"snapshot").as_ref())
            && observed.replid == REPLID
            && observed.offset == 37,
        "F_FULLSYNC_FAILED_SHUTDOWN_DID_NOT_REOPEN: {observed:?}"
    );
}
