//! Common TCP admission boundary oracles. Hooks never alter product state.
use super::*;
use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

type Hook = Box<dyn FnOnce()>;
type WaitingHook = Box<dyn Fn(&dyn Fn() -> bool) -> bool>;
thread_local! {
    static NEXT_COMMAND: RefCell<Option<Hook>> = const { RefCell::new(None) };
    static TRANSITION: RefCell<Option<Hook>> = const { RefCell::new(None) };
    static NEXT_FRAME_PARSE: RefCell<Option<Hook>> = const { RefCell::new(None) };
    static WAITING_ACTIVITY: RefCell<Option<WaitingHook>> = const { RefCell::new(None) };
}

enum HookKind {
    NextCommand,
    Transition,
    NextFrameParse,
    WaitingActivity,
}
struct ResetHook(HookKind);
impl Drop for ResetHook {
    fn drop(&mut self) {
        match self.0 {
            HookKind::NextCommand => NEXT_COMMAND.with_borrow_mut(|slot| {
                slot.take();
            }),
            HookKind::Transition => TRANSITION.with_borrow_mut(|slot| {
                slot.take();
            }),
            HookKind::NextFrameParse => NEXT_FRAME_PARSE.with_borrow_mut(|slot| {
                slot.take();
            }),
            HookKind::WaitingActivity => WAITING_ACTIVITY.with_borrow_mut(|slot| {
                slot.take();
            }),
        }
    }
}
fn on_next_command(run: impl FnOnce() + 'static) -> ResetHook {
    NEXT_COMMAND.with_borrow_mut(|slot| {
        assert!(slot.is_none());
        *slot = Some(Box::new(run));
    });
    ResetHook(HookKind::NextCommand)
}
fn on_transition(run: impl FnOnce() + 'static) -> ResetHook {
    TRANSITION.with_borrow_mut(|slot| {
        assert!(slot.is_none());
        *slot = Some(Box::new(run));
    });
    ResetHook(HookKind::Transition)
}
fn on_next_frame_parse(run: impl FnOnce() + 'static) -> ResetHook {
    NEXT_FRAME_PARSE.with_borrow_mut(|slot| {
        assert!(slot.is_none());
        *slot = Some(Box::new(run));
    });
    ResetHook(HookKind::NextFrameParse)
}
fn on_waiting_activity(run: impl Fn(&dyn Fn() -> bool) -> bool + 'static) -> ResetHook {
    WAITING_ACTIVITY.with_borrow_mut(|slot| {
        assert!(slot.is_none());
        *slot = Some(Box::new(run));
    });
    ResetHook(HookKind::WaitingActivity)
}
pub(crate) fn controller_waiting_for_activity(still_executing: impl Fn() -> bool) {
    WAITING_ACTIVITY.with_borrow_mut(|slot| {
        if slot.as_ref().is_some_and(|run| run(&still_executing)) {
            slot.take();
        }
    });
}
pub(super) fn before_next_frame_parse() {
    let run = NEXT_FRAME_PARSE.with_borrow_mut(Option::take);
    if let Some(run) = run {
        run();
    }
}
pub(super) fn before_next_command() {
    let run = NEXT_COMMAND.with_borrow_mut(Option::take);
    if let Some(run) = run {
        run();
    }
}
pub(crate) fn transition_published() {
    let run = TRANSITION.with_borrow_mut(Option::take);
    if let Some(run) = run {
        run();
    }
}

const WATCHDOG: Duration = Duration::from_secs(10);

fn request(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", parts.len()).into_bytes();
    for part in parts {
        resp::bulk(&mut out, Some(part));
    }
    out
}

struct Peer<'a> {
    connection: Connection,
    reader: TcpStream,
    delivery: session::Delivery<'a>,
}
impl<'a> Peer<'a> {
    fn new(waiters: &'a session::Waiters) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let reader = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        reader.set_read_timeout(Some(WATCHDOG)).unwrap();
        let connection = Connection::new(listener.accept().unwrap().0).unwrap();
        waiters.clients.register(&connection.session.record);
        Self {
            connection,
            reader,
            delivery: session::Delivery::new(&waiters.channels, waiters),
        }
    }
    fn queue(&mut self, bytes: &[u8]) {
        self.connection.rx.extend_from_slice(bytes);
        self.connection.buffered = true;
    }
    fn step(&mut self, db: &Memory) {
        let mut turn = TurnState {
            membarrier: client::pause::membarrier_enabled(),
            ..TurnState::default()
        };
        assert!(
            self.connection
                .step_with_session(
                    db,
                    0,
                    &mut self.delivery,
                    0,
                    &mut turn,
                    #[cfg(all(
                        target_os = "linux",
                        feature = "io-uring",
                        feature = "replication"
                    ))]
                    None
                )
                .unwrap()
        );
    }
    #[track_caller]
    fn expect(&mut self, expected: &[u8]) {
        let caller = std::panic::Location::caller();
        let mut reply = vec![0; expected.len()];
        self.reader.read_exact(&mut reply).unwrap_or_else(|error| {
            panic!("reply read failed at {caller}: {error}; expected {expected:?}, received {reply:?}, consumed {}, buffered {}, waiting {}", self.connection.decoder.start, self.connection.buffered, self.connection.session.wait.is_some())
        });
        assert_eq!(reply, expected);
    }
}

// The first hook is after the first real command has finished its effects and
// reply, but before the next command. The second is after the controller's
// real transition=true store and before await_activities. Channels establish
// the ordering; their timeouts are deadlock watchdogs, not readiness evidence.
fn transition_between_commands(db: &Memory, writer: &mut Peer<'_>, controller: &mut Peer<'_>) {
    let (first_done, first_seen) = mpsc::channel();
    let (transition_done, transition_seen) = mpsc::channel();
    let _hook = on_next_command(move || {
        first_done.send(()).unwrap();
        transition_seen.recv_timeout(WATCHDOG).unwrap();
    });
    std::thread::scope(|scope| {
        let controller = scope.spawn(move || {
            first_seen.recv_timeout(WATCHDOG).unwrap();
            let _hook = on_transition(move || transition_done.send(()).unwrap());
            controller.step(db);
        });
        writer.step(db);
        controller.join().unwrap();
    });
}

#[test]
fn every_transition_still_requests_exclusive_admission() {
    use client::pause::Barrier;
    let session = session::Session::default();
    for (command, expected) in [
        ("CLIENT PAUSE", Barrier::Pause),
        ("client unpause", Barrier::Resume),
        ("MoNiToR", Barrier::Pause),
        #[cfg(feature = "cluster")]
        ("CLUSTER SETSLOT", Barrier::Pause),
        #[cfg(feature = "replication")]
        ("REPLICAOF", Barrier::Pause),
        #[cfg(feature = "replication")]
        ("SLAVEOF", Barrier::Pause),
    ] {
        let split = command.find(' ').unwrap_or(command.len());
        let spans = [(0, split), (split + 1, command.len())];
        let args = resp::Args::from_spans(
            command.as_bytes(),
            &spans[..if split == command.len() { 1 } else { 2 }],
        );
        assert!(session.pause_barrier(args) == expected, "{command}");
    }
}

#[test]
fn turn_transition_rechecks_pause_all_and_write_for_each_command() {
    for mode in [b"ALL".as_slice(), b"WRITE".as_slice()] {
        let waiters = session::Waiters::default();
        let db = Memory::new(8);
        let mut writer = Peer::new(&waiters);
        let mut controller = Peer::new(&waiters);
        let first = request(&[b"SET", b"item", b"before"]);
        let read = request(&[b"GET", b"item"]);
        let second = request(&[b"SET", b"item", b"after"]);
        writer.queue(&first);
        writer.queue(&read);
        writer.queue(&second);
        controller.queue(&request(&[b"CLIENT", b"PAUSE", b"600000", mode]));

        transition_between_commands(&db, &mut writer, &mut controller);
        controller.expect(resp::OK);
        assert_eq!(
            db.get(b"item", |value| value.map(<[u8]>::to_vec)).unwrap(),
            Some(b"before".to_vec())
        );

        // The first attempt may stop on transition=true before WRITE pause
        // is published. After controller completion, READ is allowed by WRITE
        // but SET must still wait; ALL keeps both commands postponed.
        writer.step(&db);
        assert!(writer.connection.session.wait.is_some());
        assert_eq!(
            writer.connection.decoder.start,
            first.len() + if mode == b"WRITE" { read.len() } else { 0 }
        );
        let mut prefix = resp::OK.to_vec();
        if mode == b"WRITE" {
            resp::bulk(&mut prefix, Some(b"before"));
        }
        writer.expect(&prefix);
        assert_eq!(
            db.get(b"item", |value| value.map(<[u8]>::to_vec)).unwrap(),
            Some(b"before".to_vec())
        );

        controller.queue(&request(&[b"CLIENT", b"UNPAUSE"]));
        controller.step(&db);
        controller.expect(resp::OK);
        writer.step(&db);
        let mut resumed = Vec::new();
        if mode == b"ALL" {
            resp::bulk(&mut resumed, Some(b"before"));
        }
        resumed.extend_from_slice(resp::OK);
        writer.expect(&resumed);
        assert!(writer.connection.session.wait.is_none());
        assert_eq!(
            db.get(b"item", |value| value.map(<[u8]>::to_vec)).unwrap(),
            Some(b"after".to_vec())
        );
    }
}

#[test]
fn turn_same_connection_exclusive_and_exec_keep_reply_and_effect_order() {
    let waiters = session::Waiters::default();
    let db = Memory::new(8);
    let mut peer = Peer::new(&waiters);
    for args in [
        vec![b"SET".as_slice(), b"item", b"one"],
        vec![b"CLIENT".as_slice(), b"PAUSE", b"0", b"ALL"],
        vec![b"SET".as_slice(), b"item", b"two"],
        vec![b"MULTI".as_slice()],
        vec![b"CLIENT".as_slice(), b"PAUSE", b"0", b"WRITE"],
        vec![b"SET".as_slice(), b"item", b"three"],
        vec![b"EXEC".as_slice()],
        vec![b"GET".as_slice(), b"item"],
    ] {
        peer.queue(&request(&args));
    }
    peer.step(&db);
    peer.expect(
        b"+OK\r\n+OK\r\n+OK\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n+OK\r\n+OK\r\n$5\r\nthree\r\n",
    );
    assert!(peer.connection.session.wait.is_none());
    assert_eq!(
        db.get(b"item", |value| value.map(<[u8]>::to_vec)).unwrap(),
        Some(b"three".to_vec())
    );
}

#[test]
fn turn_monitor_activation_between_commands_observes_only_the_later_commands() {
    let waiters = session::Waiters::default();
    let db = Memory::new(8);
    let mut writer = Peer::new(&waiters);
    let mut monitor = Peer::new(&waiters);
    writer.queue(&request(&[b"SET", b"item", b"before"]));
    writer.queue(&request(&[b"SET", b"item", b"after"]));
    writer.queue(&request(&[b"GET", b"item"]));
    monitor.queue(&request(&[b"MONITOR"]));

    transition_between_commands(&db, &mut writer, &mut monitor);
    monitor.expect(resp::OK);
    writer.step(&db);
    writer.expect(b"+OK\r\n+OK\r\n$5\r\nafter\r\n");
    assert!(writer.connection.session.wait.is_none());

    // The PONG follows every already-enqueued event in the same TCP output.
    // It detects an extra or duplicated old event without a silence timeout.
    monitor.queue(&request(&[b"PING"]));
    monitor.step(&db);
    let mut output = BufReader::new(&mut monitor.reader);
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    assert!(
        line.ends_with(" \"SET\" \"item\" \"after\"\r\n"),
        "{line:?}"
    );
    line.clear();
    output.read_line(&mut line).unwrap();
    assert!(line.ends_with(" \"GET\" \"item\"\r\n"), "{line:?}");
    line.clear();
    output.read_line(&mut line).unwrap();
    assert_eq!(line, "+PONG\r\n");
}

#[test]
fn turn_single_and_large_partial_requests_release_before_the_next_owner() {
    for width in [32, 512 * 1024] {
        let waiters = session::Waiters::default();
        let db = Memory::new(8);
        let mut writer = Peer::new(&waiters);
        let mut controller = Peer::new(&waiters);
        let value = vec![b'x'; width];
        writer.queue(&request(&[b"SET", b"item", &value]));
        writer.step(&db);
        writer.expect(resp::OK);

        // A one-command turn must release even though no next command exists.
        controller.queue(&request(&[b"CLIENT", b"PAUSE", b"0", b"ALL"]));
        controller.step(&db);
        controller.expect(resp::OK);

        writer.queue(&request(&[b"SET", b"item", &value]));
        writer.queue(b"\r\n*3\r\n$3\r\nSET\r\n$4\r\nitem\r\n$1\r\n");
        writer.step(&db);
        writer.expect(resp::OK);
        assert!(writer.connection.partial.is_some());
        assert!(!writer.connection.ready_work());
        assert_eq!(
            db.get(b"item", |current| current.map(|bytes| bytes.len()))
                .unwrap(),
            Some(width)
        );

        controller.queue(&request(&[b"CLIENT", b"PAUSE", b"0", b"ALL"]));
        controller.step(&db);
        controller.expect(resp::OK);
        writer.queue(b"z\r\n");
        writer.step(&db);
        writer.expect(resp::OK);
        assert_eq!(
            db.get(b"item", |current| current.map(<[u8]>::to_vec))
                .unwrap(),
            Some(b"z".to_vec())
        );
    }
}

#[test]
fn turn_unpause_waits_for_a_controller_without_inheriting_its_all_pause() {
    let waiters = session::Waiters::default();
    let db = Memory::new(8);
    let mut controller = Peer::new(&waiters);
    let mut resumer = Peer::new(&waiters);
    let mut writer = Peer::new(&waiters);
    controller.queue(&request(&[b"CLIENT", b"PAUSE", b"600000", b"ALL"]));
    resumer.queue(&request(&[b"CLIENT", b"UNPAUSE"]));
    let (published, seen) = mpsc::channel();
    let (release, released) = mpsc::channel();
    std::thread::scope(|scope| {
        let task = scope.spawn(|| {
            let _hook = on_transition(move || {
                published.send(()).unwrap();
                released.recv_timeout(WATCHDOG).unwrap();
            });
            controller.step(&db);
        });
        seen.recv_timeout(WATCHDOG).unwrap();
        resumer.step(&db);
        assert!(resumer.connection.session.wait.is_some());
        assert_eq!(resumer.connection.decoder.start, 0);
        release.send(()).unwrap();
        task.join().unwrap();
    });
    controller.expect(resp::OK);
    resumer.step(&db);
    resumer.expect(resp::OK);
    assert!(resumer.connection.session.wait.is_none());
    writer.queue(&request(&[b"SET", b"item", b"resumed"]));
    writer.step(&db);
    writer.expect(resp::OK);
    assert_eq!(
        db.get(b"item", |value| value.map(<[u8]>::to_vec)).unwrap(),
        Some(b"resumed".to_vec())
    );
}

#[test]
fn turn_unpause_keeps_finishing_shutdown_closed_until_failure_resume() {
    let waiters = session::Waiters::default();
    let db = Memory::new(8);
    let mut controller = Peer::new(&waiters);
    let mut resumer = Peer::new(&waiters);
    let mut writer = Peer::new(&waiters);
    controller.queue(&request(&[b"CLIENT", b"PAUSE", b"600000", b"ALL"]));
    controller.step(&db);
    controller.expect(resp::OK);
    let generation = 41;
    waiters.clients.shutdown_request(generation);
    waiters.clients.shutdown_quiesce(&db, generation, true);

    resumer.queue(&request(&[b"CLIENT", b"UNPAUSE"]));
    resumer.step(&db);
    assert!(resumer.connection.session.wait.is_some());
    assert_eq!(resumer.connection.decoder.start, 0);
    writer.queue(&request(&[b"SET", b"item", b"after-resume"]));
    writer.step(&db);
    assert!(writer.connection.session.wait.is_some());
    assert_eq!(
        db.get(b"item", |value| value.map(<[u8]>::to_vec)).unwrap(),
        None
    );

    waiters.clients.shutdown_resume(&db, generation);
    resumer.step(&db);
    resumer.expect(resp::OK);
    assert!(resumer.connection.session.wait.is_none());
    writer.step(&db);
    writer.expect(resp::OK);
    assert!(writer.connection.session.wait.is_none());
    assert_eq!(
        db.get(b"item", |value| value.map(<[u8]>::to_vec)).unwrap(),
        Some(b"after-resume".to_vec())
    );
}

// The parser gate never edits product state. It holds the next decoder call
// while another real connection publishes PAUSE. A real wait-loop observation
// or the actual +OK resolves the gate; a watchdog is never a negative oracle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParseBoundaryObservation {
    Acknowledged,
    WaitingForPreviousActivity,
}

fn pause_ack_does_not_depend_on_next_frame_parse(publish_before_parse: bool) {
    let mut observations = Vec::new();
    for mode in [b"ALL".as_slice(), b"WRITE".as_slice()] {
        for partial in [false, true] {
            // Scope all sockets and delivery owners inside this case, so both
            // passing and negative outcomes close them before the final assert.
            let observation = {
                let waiters = session::Waiters::default();
                let db = Memory::new(8);
                let mut writer = Peer::new(&waiters);
                let mut controller = Peer::new(&waiters);
                let first = request(&[b"SET", b"item", b"before"]);
                writer.queue(&first);
                let value = if partial {
                    vec![b'x'; 48 * 1024]
                } else {
                    b"after".to_vec()
                };
                if partial {
                    // Below the existing 64 KiB inline limit; no LF yet.
                    writer.queue(b"SET item \"");
                    writer.queue(&value);
                } else {
                    writer.queue(&request(&[b"SET", b"item", &value]));
                }
                controller.queue(&request(&[b"CLIENT", b"PAUSE", b"600000", mode]));

                let parser_entered = Arc::new(AtomicBool::new(false));
                let (start, started) = mpsc::channel();
                let (published, seen) = mpsc::channel();
                let (event, events) = mpsc::channel();
                let (observed, observation) = mpsc::channel();
                let (thread_ready, controller_thread) = mpsc::channel();
                let before_start = start.clone();
                let _before = publish_before_parse.then(|| {
                    on_next_command(move || {
                        before_start.send(()).unwrap();
                        seen.recv_timeout(WATCHDOG).unwrap();
                    })
                });
                let parse_entered = Arc::clone(&parser_entered);
                let _parse = on_next_frame_parse(move || {
                    parse_entered.store(true, Ordering::Release);
                    if !publish_before_parse {
                        // Publish only after entering this boundary: checking
                        // transition once before the parser cannot pass this.
                        start.send(()).unwrap();
                    }
                    let thread: std::thread::Thread =
                        controller_thread.recv_timeout(WATCHDOG).unwrap();
                    // Schedule one real rescan if the controller parked on the
                    // first command before this gate. No product state changes.
                    thread.unpark();
                    let result = events
                        .recv_timeout(WATCHDOG)
                        .expect("parser-boundary infrastructure produced neither PAUSE reply nor wait observation");
                    observed.send(result).unwrap();
                });
                std::thread::scope(|scope| {
                    let control = &mut controller;
                    let database = &db;
                    let task = scope.spawn(move || {
                        thread_ready.send(std::thread::current()).unwrap();
                        started.recv_timeout(WATCHDOG).unwrap();
                        let waiting = event.clone();
                        let _waiting = on_waiting_activity(move |still_executing| {
                            if parser_entered.load(Ordering::Acquire) && still_executing() {
                                // The actual wait branch is rechecked after the
                                // parser gate, excluding a stale earlier scan.
                                let _ = waiting
                                    .send(ParseBoundaryObservation::WaitingForPreviousActivity);
                                true
                            } else {
                                false
                            }
                        });
                        let _transition = on_transition(move || {
                            if publish_before_parse {
                                published.send(()).unwrap();
                            }
                        });
                        control.step(database);
                        control.expect(resp::OK);
                        let _ = event.send(ParseBoundaryObservation::Acknowledged);
                    });
                    writer.step(&db);
                    task.join().unwrap();
                });
                let observation = observation.recv_timeout(WATCHDOG).unwrap();
                writer.expect(resp::OK);
                assert_eq!(writer.connection.decoder.start, first.len());
                assert_eq!(
                    db.get(b"item", |current| current.map(<[u8]>::to_vec))
                        .unwrap(),
                    Some(b"before".to_vec())
                );
                if partial {
                    assert!(writer.connection.partial.is_some());
                    assert!(!writer.connection.ready_work());
                    writer.queue(b"\"\r\n");
                    writer.step(&db);
                }
                assert!(writer.connection.session.wait.is_some());
                assert_eq!(
                    db.get(b"item", |current| current.map(<[u8]>::to_vec))
                        .unwrap(),
                    Some(b"before".to_vec())
                );
                controller.queue(&request(&[b"CLIENT", b"UNPAUSE"]));
                controller.step(&db);
                controller.expect(resp::OK);
                writer.step(&db);
                writer.expect(resp::OK);
                assert!(writer.connection.session.wait.is_none());
                assert_eq!(
                    db.get(b"item", |current| current.map(<[u8]>::to_vec))
                        .unwrap(),
                    Some(value)
                );
                observation
            };
            println!(
                "parse-boundary-case mode={} partial={} observation={:?} replies_and_final_value_verified=true controller_joined=true peers_dropped=true",
                std::str::from_utf8(mode).unwrap(),
                partial,
                observation
            );
            observations.push(observation);
        }
    }
    assert_eq!(
        observations,
        vec![ParseBoundaryObservation::Acknowledged; 4],
        "PAUSE still awaited previous Activity at next-frame parse"
    );
}

#[test]
fn turn_pause_published_between_commands_finishes_before_next_frame_parse() {
    pause_ack_does_not_depend_on_next_frame_parse(true);
}

#[test]
fn turn_pause_starting_at_next_frame_parse_does_not_await_the_previous_command() {
    pause_ack_does_not_depend_on_next_frame_parse(false);
}

#[test]
fn session_dispatch_agrees_across_pipeline_and_in_process_calls() {
    use resp_codec::RespVersion;
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let waiters = session::Waiters::default();
        let db = Memory::new(8);
        let mut peer = Peer::new(&waiters);
        peer.connection.session.version = version;
        let local = Memory::new(8);
        let service = EmbeddedCommands::memory(&local);
        let mut client = service.connect(version);
        let steps: &[&[&[u8]]] = &[
            &[b"SET", b"k\0", b"x\0y"],
            &[b"CLIENT", b"REPLY", b"SKIP"],
            &[b"GET", b"k\0"],
            &[b"MULTI"],
            &[b"gEt", b"k\0"],
            &[b"SET", b"k\0", b"after"],
            &[b"EXEC"],
            &[b"MGET", b"k\0", b"missing"],
            &[b"PING"],
        ];
        let mut replies = Vec::new();
        for (i, args) in steps.iter().enumerate() {
            let wire = request(args);
            peer.queue(&wire);
            let reply = if i % 2 == 0 {
                client.command(args)
            } else {
                client.request(&wire)
            };
            replies.extend(reply.unwrap());
        }
        let nil: &[u8] = if version == RespVersion::Resp3 {
            b"_\r\n"
        } else {
            b"$-1\r\n"
        };
        let expected = [
            b"+OK\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n$3\r\nx\0y\r\n+OK\r\n*2\r\n$5\r\nafter\r\n"
                .as_slice(),
            nil,
            b"+PONG\r\n",
        ]
        .concat();
        assert_eq!(replies, expected);
        peer.step(&db);
        peer.expect(&expected);
        let local_stats =
            String::from_utf8(client.command(&[b"INFO", b"COMMANDSTATS"]).unwrap()).unwrap();
        let wire_stats = waiters
            .clients
            .diagnostics
            .info(crate::diagnostics::InfoSections {
                commands: true,
                latency: false,
                stats: false,
            });
        for stats in [local_stats, wire_stats] {
            for calls in [
                "get:calls=2,",
                "set:calls=2,",
                "mget:calls=1,",
                "exec:calls=1,",
            ] {
                assert!(stats.contains(&format!("cmdstat_{calls}")), "{stats}");
            }
        }
    }
}
