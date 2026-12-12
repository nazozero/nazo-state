//! Exercise the production handoff block and ABORT with the real two locks.
use super::*;
use crate::{
    client::pause::Admission,
    engine::{Engine, Memory},
    transaction::test_support,
};
use std::{
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
};

const CHILD: &str = "NAZO_STATE_FAILOVER_LOCK_ORACLE_CHILD";
const SCHEDULE: &str = "FAILOVER_LOCK_ORACLE schedule=ready";
const COMPLETE: &str = "FAILOVER_LOCK_ORACLE completed";

struct ChildProcess(Option<Child>);
impl Drop for ChildProcess {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn bounded(name: &str, run: impl FnOnce()) {
    let module = module_path!().split_once("::").unwrap().1;
    let name = format!("{module}::{name}");
    if std::env::var(CHILD).is_ok_and(|value| value == name) {
        run();
        return;
    }
    let child = Command::new(std::env::current_exe().unwrap())
        .args([name.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, &name)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut cleanup = ChildProcess(Some(child));
    let child = cleanup.0.as_mut().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let timed_out = loop {
        if child.try_wait().unwrap().is_some() {
            break false;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            break true;
        }
        // This polling bounds the child lifetime only. The concurrent schedule
        // below is established by channels and mutex ownership, never a delay.
        thread::park_timeout(Duration::from_millis(5));
    };
    let output = cleanup.0.take().unwrap().wait_with_output().unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    let scheduled = log.contains(SCHEDULE);
    eprintln!(
        "FAILOVER_LOCK_ORACLE child_timed_out={timed_out} scheduled={scheduled} status={}\n{log}",
        output.status,
    );
    assert!(
        !timed_out,
        "child exceeded its safety deadline; deterministic schedule reached={scheduled}"
    );
    assert!(
        output.status.success(),
        "child failed before completing ABORT"
    );
    assert!(scheduled && log.contains(COMPLETE));
}

fn target() -> SocketAddr {
    ([127, 0, 0, 1], 1).into()
}

fn install_attempt(shared: &Waiters, generation: u64) -> Arc<Attempt> {
    let attempt = Arc::new(Attempt {
        generation,
        phase: AtomicU8::new(WAITING),
        target: Some(target()),
        deadline: None,
        force: false,
    });
    assert!(
        shared
            .failover
            .active
            .lock()
            .unwrap()
            .replace(attempt.clone())
            .is_none()
    );
    shared.follower.coordinating(true);
    shared.clients.failover_request(generation);
    attempt
}

fn abort(shared: &Waiters) -> Vec<u8> {
    let mut reply = Vec::new();
    shared
        .failover
        .command(
            shared,
            Args::from_spans(b"FAILOVERABORT", &[(0, 8), (8, 13)]),
            &mut reply,
        )
        .unwrap();
    reply
}

fn abort_with_history(transaction: bool) {
    let db = Arc::new(Memory::new(1));
    let shared = Arc::new(Waiters::default());
    shared.primary.enable(&*db).unwrap();
    Engine::put(
        &*db,
        b"native-tail",
        &nazo_state::native::encode_string(b"before"),
        None,
    )
    .unwrap();
    let initial = shared.primary.failover_cursor(&*db);
    assert!(initial.1 > 0);
    let attempt = install_attempt(&shared, 1);
    shared.clients.failover_quiesce(&*db, attempt.generation);

    let mut session = test_support::session(&shared);
    if transaction {
        let mut queued = Vec::new();
        test_support::command(&*db, &mut session, &shared, &[b"MULTI"], &mut queued).unwrap();
        assert_eq!(queued, b"+OK\r\n");
        queued.clear();
        test_support::command(
            &*db,
            &mut session,
            &shared,
            &[b"FAILOVER", b"ABORT"],
            &mut queued,
        )
        .unwrap();
        assert_eq!(queued, b"+QUEUED\r\n");
    }
    let args = if transaction {
        Args::from_spans(b"EXEC", &[(0, 4)])
    } else {
        Args::from_spans(b"FAILOVERABORT", &[(0, 8), (8, 13)])
    };
    let record = session.record.clone();
    let activity =
        shared
            .clients
            .admit_command(&record, session.pause_barrier(args), false, || {
                session.pause_classification(args)
            });
    assert!(matches!(activity, Admission::Active { .. }));
    // Both direct FAILOVER and EXEC own this history guard in the reactor.
    let history = shared.primary.lock_if_active().unwrap();
    let (entered, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let (captured, capture) = mpsc::channel();
    let switching_db = db.clone();
    let switching_shared = shared.clone();
    let switching_attempt = attempt.clone();
    let worker = thread::spawn(move || {
        switching_shared.failover.begin_switch(
            &switching_shared,
            &switching_attempt,
            target(),
            || {
                entered.send(()).unwrap();
                released.recv_timeout(Duration::from_secs(5)).unwrap();
                let cursor = switching_shared.primary.failover_cursor(&*switching_db);
                captured.send(cursor.clone()).unwrap();
                cursor
            },
        )
    });
    entering.recv_timeout(Duration::from_secs(5)).unwrap();
    let active_available = shared.failover.active.try_lock().is_ok();
    // A native host write is independent of client admission. The real cursor
    // must include this tail after acquiring history; ABORT must retain it.
    Engine::put(
        &*db,
        b"native-tail",
        &nazo_state::native::encode_string(b"after"),
        None,
    )
    .unwrap();
    println!(
        "{SCHEDULE} history_owned=true active_available={active_available} exec={transaction}"
    );
    release.send(()).unwrap();
    let reply = if transaction {
        let mut reply = Vec::new();
        test_support::command(&*db, &mut session, &shared, &[b"EXEC"], &mut reply).unwrap();
        reply
    } else {
        abort(&shared)
    };
    // The parent implementation cannot reach this release: ABORT waits for
    // active while the handoff worker waits for this exact history mutex.
    drop(history);
    drop(activity);
    let switched = worker.join().unwrap().unwrap();
    let captured = capture.recv_timeout(Duration::from_secs(5)).unwrap();
    shared.clients.failover_resume(&*db, attempt.generation);
    assert_eq!(
        reply,
        if transaction {
            b"*1\r\n+OK\r\n".as_slice()
        } else {
            b"+OK\r\n"
        },
    );
    assert!(active_available, "cursor pinned the failover active mutex");
    assert!(!switched, "an aborted attempt started a role transition");
    assert_eq!(attempt.phase.load(Ordering::Acquire), CANCELLED);
    assert!(!shared.failover.active());
    assert!(!shared.follower.active());
    assert!(!shared.clients.pause_active());
    assert_eq!(captured.0, initial.0);
    assert!(
        captured.1 > initial.1,
        "handoff reused its old native cursor"
    );
    assert_eq!(captured.1, shared.primary.offset());
    assert_eq!(
        Engine::get(&*db, b"native-tail", |value| value.map(<[u8]>::to_vec)).unwrap(),
        Some(nazo_state::native::encode_string(b"after").into_owned()),
    );
    println!("{COMPLETE} exec={transaction}");
}

#[test]
fn direct_abort_completes_while_handoff_waits_for_history() {
    bounded(
        "direct_abort_completes_while_handoff_waits_for_history",
        || abort_with_history(false),
    );
}

#[test]
fn exec_abort_completes_while_handoff_waits_for_history() {
    bounded(
        "exec_abort_completes_while_handoff_waits_for_history",
        || abort_with_history(true),
    );
}

#[test]
fn a_cancelled_attempt_cannot_switch_or_resume_its_replacement() {
    let db = Memory::new(1);
    let shared = Waiters::default();
    shared.primary.enable(&db).unwrap();
    let old = install_attempt(&shared, 1);
    assert_eq!(abort(&shared), b"+OK\r\n");
    let replacement = install_attempt(&shared, 2);
    assert!(
        !shared
            .failover
            .begin_switch(&shared, &old, target(), || shared
                .primary
                .failover_cursor(&db))
            .unwrap()
    );
    let still_current = shared
        .failover
        .active
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|current| Arc::ptr_eq(current, &replacement));
    shared.clients.failover_resume(&db, old.generation);
    let replacement_still_paused = shared.clients.pause_active();
    let replacement_phase = replacement.phase.load(Ordering::Acquire);
    let remained_primary = !shared.follower.active();
    assert_eq!(abort(&shared), b"+OK\r\n");
    shared.clients.failover_resume(&db, replacement.generation);
    assert!(still_current);
    assert!(replacement_still_paused);
    assert!(remained_primary);
    assert_eq!(old.phase.load(Ordering::Acquire), CANCELLED);
    assert_eq!(replacement_phase, WAITING);
    assert!(!shared.clients.pause_active());
}

#[test]
fn handoff_captures_current_native_history_before_transport_failure() {
    let db = Memory::new(1);
    let shared = Waiters::default();
    shared.primary.enable(&db).unwrap();
    let initial = shared.primary.failover_cursor(&db);
    let attempt = install_attempt(&shared, 1);
    shared.clients.failover_quiesce(&db, attempt.generation);
    Engine::put(
        &db,
        b"native-tail",
        &nazo_state::native::encode_string(b"committed"),
        None,
    )
    .unwrap();
    let mut observed = None;
    let result = shared
        .failover
        .begin_switch(&shared, &attempt, target(), || {
            let cursor = shared.primary.failover_cursor(&db);
            observed = Some(cursor.clone());
            cursor
        });
    let phase = attempt.phase.load(Ordering::Acquire);
    assert_eq!(abort(&shared), b"+OK\r\n");
    shared.clients.failover_resume(&db, attempt.generation);
    let captured = observed.unwrap();
    assert_eq!(
        result.unwrap_err().to_string(),
        "replication transport unavailable"
    );
    assert_eq!(phase, SWITCHING);
    assert_eq!(captured.0, initial.0);
    assert!(captured.1 > initial.1);
    assert_eq!(captured.1, shared.primary.offset());
    assert!(!shared.failover.active());
    assert!(!shared.follower.active());
    assert!(!shared.clients.pause_active());
    assert_eq!(
        Engine::get(&db, b"native-tail", |value| value.map(<[u8]>::to_vec)).unwrap(),
        Some(nazo_state::native::encode_string(b"committed").into_owned()),
    );
}
