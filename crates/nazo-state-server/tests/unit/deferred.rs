use super::*;

#[test]
fn worker_mode_spans_only_overlapping_executions() {
    let waiters = Waiters::default();
    let barrier = waiters.deferred.since(waiters.deferred.revision());
    let first = ActiveTurn::enter(&waiters, false).unwrap();
    let second = ActiveTurn::enter(&waiters, false).unwrap();
    drop(first);
    assert!(barrier.poll());
    let barrier = waiters.deferred.active_barrier(&waiters).unwrap();
    assert!(!barrier.poll());
    drop(second);
    assert!(barrier.poll());
}

#[test]
fn inline_admission_checks_each_physical_shard_and_rejects_overlapping_turns() {
    use crate::engine::FastCmd;
    use nazo_state::{ByteStore, DatabaseId, MemoryIntrospection};

    let waiters = Waiters::default();
    let store = ByteStore::new(8);
    let key = b"held";
    let held = store.key_shard(key).unwrap();
    let find = |same| {
        (0u32..)
            .map(u32::to_be_bytes)
            .find(|name| (store.key_shard(name) == Some(held)) == same)
            .unwrap()
    };
    let other = find(false);
    let collision = find(true);
    let independent = |db, cmd, args: &[&[u8]]| {
        waiters
            .deferred
            .independent(&store, db, cmd, Args::Borrowed(args))
            .is_some()
    };
    let get = |name: &[u8]| independent(0, FastCmd::Get, &[b"GET", name]);
    let first = ActiveTurn::enter(&waiters, true).unwrap();
    let preparing = waiters.deferred.active_barrier(&waiters).unwrap();
    assert!(get(key));
    assert!(get(&other));
    waiters
        .deferred
        .reserve_rows(&waiters, &store, Some(&[key]));
    assert!(get(&other));
    assert!(preparing.poll());
    assert!(!get(key));
    assert!(!get(&collision));
    assert!(independent(0, FastCmd::Set, &[b"SET", &other, key]));
    assert!(!independent(
        0,
        FastCmd::Mget,
        &[b"MGET", &other, &collision]
    ));
    assert!(!independent(
        0,
        FastCmd::Mset,
        &[b"MSET", &other, b"v", key, b"v"]
    ));
    for db in [0, 1, 2] {
        for name in [key.as_slice(), b"\xffreserved", &other] {
            let physical = DatabaseId(db).with_key(name, |bytes| store.key_shard(bytes));
            assert_eq!(
                independent(db, FastCmd::Get, &[b"GET", name]),
                physical != Some(held)
            );
        }
    }
    let second = ActiveTurn::enter(&waiters, false).unwrap();
    assert!(!get(&other));
    drop(second);
    assert!(get(&other));
    waiters.deferred.reserve_rows(&waiters, &store, None);
    assert!(!get(&other));
    drop(first);
    assert!(!get(&other));
}

#[test]
fn native_tasks_progress_while_all_script_workers_are_occupied() {
    use crate::session::{Blocked, unified::UnifiedCtx};
    use nazo_state::{ByteStore, MemoryIntrospection};
    use std::{sync::mpsc, time::Duration};

    let waiters = Arc::new(Waiters::default());
    let store = Arc::new(ByteStore::new(8));
    let free = (0u32..)
        .map(u32::to_be_bytes)
        .find(|k| store.key_shard(k) != store.key_shard(b"held"))
        .unwrap();
    let queue = Queue::<mpsc::Receiver<()>>::default();
    let (started, ready) = mpsc::channel();
    let mut releases = Vec::new();
    for _ in 0..4 {
        let (release, stop) = mpsc::channel();
        releases.push(release);
        let waiters = waiters.clone();
        let store = store.clone();
        let started = started.clone();
        queue
            .submit(
                stop,
                "test-script",
                || {
                    move |stop| {
                        let _turn = ActiveTurn::enter(&waiters, true).unwrap();
                        waiters
                            .deferred
                            .reserve_rows(&waiters, store.as_ref(), Some(&[b"held"]));
                        started.send(()).unwrap();
                        let _ = stop.recv();
                    }
                },
                || io::Error::other("queue full"),
            )
            .unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    let mut client = Session::default();
    let mut last = u16::MAX;
    let mut ctx = UnifiedCtx {
        waiters: &waiters,
        cpu: None,
        last_cmd_id: &mut last,
        shard: None,
        turn_cpu: None,
        tsc_ready: false,
        ticks_2us: 0,
        membarrier: false,
        embedded_tick: None,
    };
    let mut out = Vec::new();
    // A pipelined GET borrows the frame. The independence check must cover
    // consumption of the reply, then release its guard for the next command.
    store.insert(&free, b"read");
    let frame = [b"GET".as_slice(), &free].concat();
    let spans = [(0, 3), (3, frame.len())];
    let args = Args::from_spans(&frame, &spans);
    assert!(
        client
            .try_execute_unified::<true, _>(
                store.as_ref(),
                args,
                &mut out,
                &mut ctx,
                |out, reply, version| {
                    assert!(waiters.deferred.active.try_write().is_err());
                    reply.append(out, version);
                    0
                }
            )
            .unwrap()
    );
    assert_eq!(out, b"$4\r\nread\r\n");
    assert!(waiters.deferred.active.try_write().is_ok());
    out.clear();
    let mut run = |key: &[u8]| {
        client
            .try_execute_unified::<true, _>(
                store.as_ref(),
                Args::Borrowed(&[b"SET", key, b"value"]),
                &mut out,
                &mut ctx,
                |_, _, _| unreachable!(),
            )
            .unwrap()
    };
    assert!(run(&free));
    assert!(!run(b"held"));
    assert_eq!(out, b"+OK\r\n");
    assert_eq!(store.get_owned(&free).as_deref(), Some(b"value".as_slice()));
    assert_eq!(store.get_owned(b"held"), None);
    assert!(matches!(
        client.blocked(),
        Some(Blocked::DeferredBarrier(_))
    ));
    drop(releases);
}

#[test]
fn unblock_targets_only_the_wait_after_a_deferred_command() -> io::Result<()> {
    use crate::connection::{Connection, TurnState};
    use std::{net::TcpListener, sync::mpsc, time::Duration};

    // Hold the task before the worker begins. No scheduler or script timing
    // determines when the other client attempts to unblock this connection.
    let waiters = Waiters::default();
    let (send, submitted) = mpsc::channel();
    assert!(
        waiters
            .deferred
            .execute
            .set(Arc::new(move |task| {
                send.send(task).unwrap();
            }))
            .is_ok()
    );
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let _client = TcpStream::connect(listener.local_addr()?)?;
    let mut peer = Connection::<TcpStream>::new(listener.accept()?.0)?;
    let record = peer.session.record.clone();
    waiters.clients.register(&record);
    let controller = Session::default();
    let id = record.id.to_string();
    let unblock = |reason: &[u8]| {
        let mut out = Vec::new();
        let args = [b"CLIENT".as_slice(), b"UNBLOCK", id.as_bytes(), reason];
        assert!(
            waiters
                .clients
                .command(&controller.record, Args::Borrowed(&args), &mut out)
        );
        out
    };
    let mut delivery = Delivery::new(&waiters);
    let db = crate::memory::Memory::new(4);
    let mut step = |peer: &mut Connection| -> io::Result<()> {
        assert!(peer.step_with_session(
            &db,
            0,
            &mut delivery,
            1,
            &mut TurnState::default(),
            #[cfg(all(target_os = "linux", feature = "io-uring", feature = "replication"))]
            None,
        )?);
        Ok(())
    };
    peer.rx
        .extend_from_slice(b"*3\r\n$4\r\nEVAL\r\n$8\r\nreturn 1\r\n$1\r\n0\r\n");
    peer.buffered = true;
    step(&mut peer)?;
    let task = submitted.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(record.waiting.load(Ordering::Acquire));
    assert_eq!(unblock(b"TIMEOUT"), b":0\r\n");
    assert_eq!(unblock(b"ERROR"), b":0\r\n");
    assert_eq!(record.unblock.load(Ordering::Acquire), 0);
    let session = task.take_session();
    task.finish(session, Ok((b":1\r\n".to_vec(), false)));
    step(&mut peer)?;
    assert!(!record.waiting.load(Ordering::Acquire));
    assert!(!record.postponed.load(Ordering::Acquire));

    peer.rx
        .extend_from_slice(b"*3\r\n$5\r\nBLPOP\r\n$1\r\nk\r\n$1\r\n0\r\n");
    peer.buffered = true;
    step(&mut peer)?;
    step(&mut peer)?;
    assert!(record.waiting.load(Ordering::Acquire));
    assert_eq!(unblock(b"ERROR"), b":1\r\n");
    step(&mut peer)?;
    assert!(!record.waiting.load(Ordering::Acquire));
    assert_eq!(record.unblock.load(Ordering::Acquire), 0);
    peer.unregister(&mut delivery, 1);
    Ok(())
}
