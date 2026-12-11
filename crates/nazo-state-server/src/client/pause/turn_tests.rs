//! Shared wire-path oracles: these use only the original Connection/Engine APIs.
use super::*;
use crate::{
    Connection,
    engine::Memory,
    session::{Blocked, Delivery, Waiters},
};
use nazo_state::{Change, EntryRef};
use std::{
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::mpsc,
};

const LIMIT: Duration = Duration::from_secs(3);

// A self-wait regression must fail this test, not leave the harness joining a
// permanently blocked scoped thread. Successful workers are always joined.
fn bounded(run: impl FnOnce() + Send + 'static) {
    let (done, result) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        run();
        done.send(()).unwrap();
    });
    result
        .recv_timeout(Duration::from_secs(10))
        .expect("wire admission oracle did not finish");
    worker.join().unwrap();
}

fn wire(commands: &[&[&[u8]]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for command in commands {
        write!(&mut bytes, "*{}\r\n", command.len()).unwrap();
        for argument in *command {
            write!(&mut bytes, "${}\r\n", argument.len()).unwrap();
            bytes.extend_from_slice(argument);
            bytes.extend_from_slice(b"\r\n");
        }
    }
    bytes
}

fn pair(waiters: &Waiters) -> (Connection, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let reader = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    reader.set_read_timeout(Some(LIMIT)).unwrap();
    let connection = Connection::new(listener.accept().unwrap().0).unwrap();
    waiters.clients.register(&connection.session.record);
    (connection, reader)
}

fn enqueue(connection: &mut Connection, commands: &[&[&[u8]]]) {
    connection.rx.extend(wire(commands));
    connection.buffered = true;
}

fn step(connection: &mut Connection, db: &impl Engine, waiters: &Waiters) -> io::Result<bool> {
    connection.step_with_session(
        db,
        0,
        false,
        &mut Delivery::new(&waiters.channels, waiters),
        0,
    )
}

#[track_caller]
fn reply(reader: &mut TcpStream, expected: &[u8]) {
    let mut bytes = vec![0; expected.len()];
    let caller = std::panic::Location::caller();
    if let Err(error) = reader.read_exact(&mut bytes) {
        panic!(
            "wire reply at {caller}: read_exact failed: {error}; expected {expected:?}; receive buffer {bytes:?}"
        );
    }
    assert_eq!(bytes, expected, "wire reply at {caller}");
}

#[track_caller]
fn control(db: &Memory, waiters: &Waiters, args: &[&[u8]]) {
    let (mut connection, mut reader) = pair(waiters);
    enqueue(&mut connection, &[args]);
    assert!(step(&mut connection, db, waiters).unwrap());
    assert!(!connection.session.record.executing.load(Ordering::SeqCst));
    reply(&mut reader, b"+OK\r\n");
}

#[test]
fn wire_turn_retires_before_same_record_pause_and_monitor() {
    bounded(|| {
        let db = Memory::new(8);
        let waiters = Waiters::default();
        let (mut monitor, mut monitor_reader) = pair(&waiters);
        enqueue(
            &mut monitor,
            &[
                &[b"PING"],
                &[b"CLIENT", b"PAUSE", b"0"],
                &[b"PING"],
                &[b"MONITOR"],
            ],
        );
        assert!(step(&mut monitor, &db, &waiters).unwrap());
        reply(&mut monitor_reader, b"+PONG\r\n+OK\r\n+PONG\r\n+OK\r\n");
        assert!(monitor.session.record.monitor.load(Ordering::Acquire));
        assert!(!monitor.session.record.executing.load(Ordering::SeqCst));

        let (mut writer, mut writer_reader) = pair(&waiters);
        enqueue(
            &mut writer,
            &[
                &[b"SET", b"seen", b"first"],
                &[b"GET", b"seen"],
                &[b"SET", b"seen", b"second"],
            ],
        );
        assert!(step(&mut writer, &db, &waiters).unwrap());
        reply(&mut writer_reader, b"+OK\r\n$5\r\nfirst\r\n+OK\r\n");
        assert!(writer.session.wait.is_none());
        assert!(!writer.session.record.executing.load(Ordering::SeqCst));
        let mut frames = Vec::new();
        assert!(!monitor.session.record.drain_pushes(&mut frames));
        let frames = String::from_utf8(frames).unwrap();
        let commands: Vec<_> = frames
            .lines()
            .map(|line| line.split_once("] ").unwrap().1)
            .collect();
        assert_eq!(
            commands,
            [
                "\"SET\" \"seen\" \"first\"",
                "\"GET\" \"seen\"",
                "\"SET\" \"seen\" \"second\"",
            ]
        );
    });
}

#[cfg(feature = "lua")]
#[test]
fn wire_turn_retires_before_exec_with_lua_and_resumes_after_it() {
    bounded(|| {
        let db = Memory::new(8);
        let waiters = Waiters::default();
        let (mut connection, mut reader) = pair(&waiters);
        enqueue(
            &mut connection,
            &[
                &[b"PING"],
                &[b"MULTI"],
                &[b"EVAL", b"return redis.call('SET','script','value')", b"0"],
                &[b"EXEC"],
                &[b"GET", b"script"],
                &[b"PING"],
            ],
        );
        assert!(step(&mut connection, &db, &waiters).unwrap());
        reply(
            &mut reader,
            b"+PONG\r\n+OK\r\n+QUEUED\r\n*1\r\n+OK\r\n$5\r\nvalue\r\n+PONG\r\n",
        );
        assert!(connection.session.wait.is_none());
        assert!(!connection.session.record.executing.load(Ordering::SeqCst));
        assert!(!waiters.clients.script_active());
        assert_eq!(db.get_owned(b"script"), Some(b"value".to_vec()));
    });
}

enum ReadAction {
    Hold {
        entered: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
    },
    Error,
    Panic,
}
struct ReadHook {
    inner: Arc<Memory>,
    action: ReadAction,
}
impl Engine for ReadHook {
    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        if key == b"held" {
            match &self.action {
                ReadAction::Hold { entered, release } => {
                    entered.send(()).unwrap();
                    release.lock().unwrap().recv_timeout(LIMIT).unwrap();
                }
                ReadAction::Error => return Err(io::Error::other("wire admission test failure")),
                ReadAction::Panic => panic!("wire admission test panic"),
            }
        }
        Engine::get(&*self.inner, key, read)
    }
    fn update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        Engine::update(&*self.inner, key, edit)
    }
    fn put(&self, key: &[u8], value: &[u8], expires_at: Option<Instant>) -> io::Result<()> {
        Engine::put(&*self.inner, key, value, expires_at)
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        Engine::delete(&*self.inner, key)
    }
    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        Engine::replace_many(&*self.inner, entries)
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        Engine::remove_many(&*self.inner, keys)
    }
    fn expire(&self, key: &[u8], expires_at: Option<Instant>) -> io::Result<bool> {
        Engine::expire(&*self.inner, key, expires_at)
    }
    fn expire_if(
        &self,
        key: &[u8],
        expires_at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        Engine::expire_if(&*self.inner, key, expires_at, accept)
    }
    fn sweep(&self) -> io::Result<()> {
        Engine::sweep(&*self.inner)
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        Engine::read_many_dyn(&*self.inner, keys, read)
    }
}

#[test]
fn wire_turn_external_pause_waits_for_the_second_command_even_after_close() {
    bounded(|| {
        for closed in [false, true] {
            let db = Arc::new(Memory::new(8));
            db.put(b"held", b"value", None).unwrap();
            let waiters = Arc::new(Waiters::default());
            let (mut writer, mut reader) = pair(&waiters);
            let record = writer.session.record.clone();
            enqueue(
                &mut writer,
                &[
                    &[b"PING"],
                    &[b"GET", b"held"],
                    &[b"SET", b"after", b"value"],
                ],
            );
            let (entered, inside) = mpsc::channel();
            let (release, resume) = mpsc::channel();
            let hook = ReadHook {
                inner: db.clone(),
                action: ReadAction::Hold {
                    entered,
                    release: Mutex::new(resume),
                },
            };
            let (finished, result) = mpsc::channel();
            let worker_waiters = waiters.clone();
            let worker = std::thread::spawn(move || {
                let outcome = step(&mut writer, &hook, &worker_waiters);
                assert!(finished.send((writer, outcome)).is_ok());
            });
            inside.recv_timeout(LIMIT).unwrap();
            assert!(record.executing.load(Ordering::SeqCst));
            if closed {
                // CLIENT KILL's existing path closes the actual registered socket.
                record.kill(0);
                assert!(record.closed.load(Ordering::Acquire));
            }

            let (mut controller, mut controller_reader) = pair(&waiters);
            enqueue(
                &mut controller,
                &[&[b"CLIENT", b"PAUSE", b"60000", b"WRITE"]],
            );
            let (acquired, barrier_result) = mpsc::channel();
            let control_waiters = waiters.clone();
            let control_db = db.clone();
            let barrier = std::thread::spawn(move || {
                acquired
                    .send(step(&mut controller, &*control_db, &control_waiters))
                    .unwrap();
            });
            let until = Instant::now() + LIMIT;
            while !waiters.clients.pause.transition.load(Ordering::SeqCst) {
                assert!(Instant::now() < until, "controller did not close admission");
                std::thread::yield_now();
            }
            assert!(matches!(
                barrier_result.try_recv(),
                Err(mpsc::TryRecvError::Empty)
            ));
            assert_eq!(db.get_owned(b"after"), None);
            release.send(()).unwrap();
            let (mut writer, outcome) = result.recv_timeout(LIMIT).unwrap();
            assert!(barrier_result.recv_timeout(LIMIT).unwrap().unwrap());
            worker.join().unwrap();
            barrier.join().unwrap();
            reply(&mut controller_reader, b"+OK\r\n");
            assert!(!record.executing.load(Ordering::SeqCst));
            assert_eq!(db.get_owned(b"after"), None);
            if closed {
                match outcome {
                    Ok(live) => assert!(!live),
                    Err(error) => assert!(matches!(
                        error.kind(),
                        io::ErrorKind::BrokenPipe
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::NotConnected
                    )),
                }
            } else {
                assert!(outcome.unwrap());
                assert!(matches!(
                    writer.session.wait.as_deref(),
                    Some(Blocked::ClientPause(_))
                ));
                control(&db, &waiters, &[b"CLIENT", b"UNPAUSE"]);
                assert!(step(&mut writer, &*db, &waiters).unwrap());
                assert!(writer.session.wait.is_none());
                assert!(!record.waiting.load(Ordering::Acquire));
                assert!(!record.executing.load(Ordering::SeqCst));
                assert_eq!(db.get_owned(b"after"), Some(b"value".to_vec()));
                reply(&mut reader, b"+PONG\r\n$5\r\nvalue\r\n+OK\r\n");
            }
        }
    });
}

#[test]
fn wire_turn_retires_when_a_blocking_command_registers_and_resumes() {
    bounded(|| {
        let db = Memory::new(8);
        let waiters = Waiters::default();
        let (mut blocked, mut reader) = pair(&waiters);
        enqueue(
            &mut blocked,
            &[
                &[b"PING"],
                &[b"BLPOP", b"queue", b"0"],
                &[b"SET", b"after", b"value"],
            ],
        );
        assert!(step(&mut blocked, &db, &waiters).unwrap());
        assert!(matches!(
            blocked.session.wait.as_deref(),
            Some(Blocked::List(_))
        ));
        assert!(blocked.session.record.waiting.load(Ordering::Acquire));
        assert!(!blocked.session.record.executing.load(Ordering::SeqCst));
        assert_eq!(db.get_owned(b"after"), None);
        reply(&mut reader, b"+PONG\r\n");
        // Redis permits UNPAUSE during WRITE. ALL also postpones UNPAUSE;
        // the separate wire oracle below retains that stricter contract.
        control(&db, &waiters, &[b"CLIENT", b"PAUSE", b"60000", b"WRITE"]);
        assert!(step(&mut blocked, &db, &waiters).unwrap());
        assert!(blocked.session.wait.is_some());
        assert!(!blocked.session.record.executing.load(Ordering::SeqCst));
        control(&db, &waiters, &[b"CLIENT", b"UNPAUSE"]);
        let (mut producer, mut producer_reader) = pair(&waiters);
        enqueue(&mut producer, &[&[b"LPUSH", b"queue", b"item"]]);
        assert!(step(&mut producer, &db, &waiters).unwrap());
        reply(&mut producer_reader, b":1\r\n");
        assert!(step(&mut blocked, &db, &waiters).unwrap());
        assert!(blocked.session.wait.is_none());
        assert!(!blocked.session.record.waiting.load(Ordering::Acquire));
        assert!(!blocked.session.record.executing.load(Ordering::SeqCst));
        assert_eq!(db.get_owned(b"after"), Some(b"value".to_vec()));
        reply(&mut reader, b"*2\r\n$5\r\nqueue\r\n$4\r\nitem\r\n+OK\r\n");
    });
}

#[test]
fn wire_turn_all_pause_defers_unpause_and_preserves_buffered_writes() {
    bounded(|| {
        let db = Memory::new(8);
        db.put(b"untouched", b"original", None).unwrap();
        let waiters = Waiters::default();
        control(&db, &waiters, &[b"CLIENT", b"PAUSE", b"60000", b"ALL"]);
        let (mut controller, reader) = pair(&waiters);
        enqueue(
            &mut controller,
            &[
                &[b"CLIENT", b"UNPAUSE"],
                &[b"SET", b"after", b"value"],
                &[b"SET", b"untouched", b"changed"],
            ],
        );
        let input = controller.rx.clone();
        let start = controller.decoder.start;
        reader.set_nonblocking(true).unwrap();
        for _ in 0..2 {
            // The second step also checks the postponed wait/retry path.
            assert!(step(&mut controller, &db, &waiters).unwrap());
            assert!(matches!(
                controller.session.wait.as_deref(),
                Some(Blocked::ClientPause(_))
            ));
            assert!(controller.session.record.waiting.load(Ordering::Acquire));
            assert!(controller.session.record.postponed.load(Ordering::Acquire));
            assert!(!controller.session.record.executing.load(Ordering::SeqCst));
            assert_eq!(controller.decoder.start, start);
            assert_eq!(controller.rx, input);
            assert_eq!(db.get_owned(b"after"), None);
            assert_eq!(db.get_owned(b"untouched"), Some(b"original".to_vec()));
            let observed = reader.peek(&mut [0; 1]);
            assert!(
                matches!(&observed, Err(error) if error.kind() == io::ErrorKind::WouldBlock),
                "PAUSE ALL must defer the complete UNPAUSE reply: {observed:?}"
            );
        }
        // No synthetic clock or administrative bypass: normal object drops end
        // this isolated test while the real 60-second pause remains configured.
    });
}

#[test]
fn wire_turn_retires_at_the_command_budget_and_partial_frame_boundary() {
    bounded(|| {
        let db = Memory::new(8);
        let waiters = Waiters::default();
        let (mut connection, mut reader) = pair(&waiters);
        let ping = wire(&[&[b"PING"]]);
        connection.rx = ping.repeat(crate::COMMAND_BUDGET + 1);
        connection
            .rx
            .extend_from_slice(b"*2\r\n$3\r\nGET\r\n$4\r\nhe");
        connection.buffered = true;
        assert!(step(&mut connection, &db, &waiters).unwrap());
        assert_eq!(connection.decoder.start, crate::COMMAND_BUDGET * ping.len());
        assert!(connection.ready_work());
        assert!(!connection.session.record.executing.load(Ordering::SeqCst));
        reply(&mut reader, &b"+PONG\r\n".repeat(crate::COMMAND_BUDGET));
        control(&db, &waiters, &[b"CLIENT", b"PAUSE", b"0"]);
        assert!(step(&mut connection, &db, &waiters).unwrap());
        assert!(connection.partial.is_some());
        assert!(!connection.ready_work());
        assert!(!connection.session.record.executing.load(Ordering::SeqCst));
        reply(&mut reader, b"+PONG\r\n");
        control(&db, &waiters, &[b"CLIENT", b"PAUSE", b"0"]);
        connection.rx.extend_from_slice(b"ld\r\n");
        connection.buffered = true;
        assert!(step(&mut connection, &db, &waiters).unwrap());
        assert!(connection.partial.is_none());
        assert!(!connection.session.record.executing.load(Ordering::SeqCst));
        reply(&mut reader, b"$-1\r\n");
    });
}

#[test]
fn wire_turn_retires_on_storage_failure_and_unwind_without_running_the_tail() {
    bounded(|| {
        for panics in [false, true] {
            let db = Arc::new(Memory::new(8));
            let waiters = Waiters::default();
            let (mut connection, mut reader) = pair(&waiters);
            enqueue(
                &mut connection,
                &[
                    &[b"SET", b"before", b"value"],
                    &[b"GET", b"held"],
                    &[b"SET", b"after", b"value"],
                ],
            );
            let hook = ReadHook {
                inner: db.clone(),
                action: if panics {
                    ReadAction::Panic
                } else {
                    ReadAction::Error
                },
            };
            let outcome = catch_unwind(AssertUnwindSafe(|| step(&mut connection, &hook, &waiters)));
            if panics {
                assert!(outcome.is_err());
            } else {
                assert!(!outcome.unwrap().unwrap());
                reply(&mut reader, b"+OK\r\n-MISCONF storage operation failed\r\n");
            }
            assert!(!connection.session.record.executing.load(Ordering::SeqCst));
            assert_eq!(db.get_owned(b"before"), Some(b"value".to_vec()));
            assert_eq!(db.get_owned(b"after"), None);
            control(&db, &waiters, &[b"CLIENT", b"PAUSE", b"0"]);
        }
    });
}
