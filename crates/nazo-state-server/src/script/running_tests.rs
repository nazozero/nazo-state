//! Host diagnostic ownership is independent of a function library's Lua state.
//! The STATS gate deliberately exercises the local lock contract without the
//! public admission layer draining the reader before script completion.
use super::*;
use crate::{
    client::{Record, pause},
    engine::Memory,
    resp_codec::{Frame, Limits, decode},
};
use std::{
    cell::Cell,
    sync::{
        atomic::Ordering,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::Duration,
};

const WATCHDOG: Duration = Duration::from_secs(15);

struct StatsGate {
    reached: Sender<()>,
    resume: Receiver<()>,
}

thread_local! {
    // Only the one reader thread explicitly armed by the race test pauses.
    static NEXT_STATS: Cell<Option<StatsGate>> = const { Cell::new(None) };
}

pub(super) fn before_stats_details() {
    let Some(gate) = NEXT_STATS.take() else {
        return;
    };
    let _ = gate.reached.send(());
    match gate.resume.recv_timeout(WATCHDOG) {
        Ok(()) | Err(RecvTimeoutError::Disconnected) => {}
        Err(RecvTimeoutError::Timeout) => panic!("STATS controller missed its release"),
    }
}

fn with_args<R>(parts: &[&[u8]], run: impl FnOnce(Args<'_>) -> R) -> R {
    let mut bytes = Vec::new();
    let spans = parts
        .iter()
        .map(|part| {
            let start = bytes.len();
            bytes.extend_from_slice(part);
            (start, bytes.len())
        })
        .collect::<Vec<_>>();
    run(Args::from_spans(&bytes, &spans))
}

fn command(db: &Memory, waiters: &Waiters, parts: &[&[u8]], version: RespVersion) -> Vec<u8> {
    with_args(parts, |args| {
        let record = Record::new(1);
        waiters.clients.register(&record);
        let admission = waiters.clients.admit_command(
            &record,
            if barrier(args) {
                pause::Barrier::Script
            } else {
                pause::Barrier::None
            },
            pause::interrupt(args),
            || {
                Some(pause::Classification {
                    writes: barrier(args),
                    allow_busy: false,
                })
            },
        );
        assert!(matches!(
            &admission,
            pause::Admission::Active { .. } | pause::Admission::Exclusive { .. }
        ));
        let mut out = Vec::new();
        assert!(run(db, DatabaseId(0), args, version, waiters, &mut out).unwrap());
        out
    })
}

fn reply(bytes: &[u8], version: RespVersion) -> Frame<'_> {
    let (value, used) = decode(bytes, version, Limits::default()).unwrap().unwrap();
    assert_eq!(used, bytes.len(), "reply must contain one complete frame");
    value
}

fn field<'frame, 'bytes>(value: &'frame Frame<'bytes>, name: &[u8]) -> &'frame Frame<'bytes> {
    match value {
        Frame::Map(entries) => entries
            .iter()
            .find_map(|(key, value)| (key == &Frame::Bulk(name)).then_some(value))
            .expect("missing RESP3 field"),
        Frame::Array(entries) => entries
            .as_chunks::<2>()
            .0
            .iter()
            .find_map(|pair| (pair[0] == Frame::Bulk(name)).then_some(&pair[1]))
            .expect("missing RESP2 field"),
        other => panic!("expected a map-shaped reply, got {other:?}"),
    }
}

fn owner(library: &library::Library, name: &[u8]) -> Arc<Running> {
    library.with_function(library.select(name).unwrap().0, |vm, _| vm.running.clone())
}

fn assert_released(running: &Running) {
    assert_eq!(running.0.load(Ordering::Acquire), 3);
    let details = running.1.lock().unwrap();
    assert!(
        details.command.is_empty()
            && details.command.capacity() == 0
            && details.name.is_empty()
            && details.name.capacity() == 0
            && details.admission.is_none(),
        "finished-fcall-retained-host-owners: command_len={}, command_capacity={}, name_capacity={}, admission={}",
        details.command.len(),
        details.command.capacity(),
        details.name.capacity(),
        details.admission.is_some(),
    );
}

#[test]
fn completed_fcall_releases_each_library_command_and_preserves_binary_upvalues() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let db = Memory::new(4);
        let waiters = Waiters::default();
        let names = [b"retained_alpha".as_slice(), b"retained_beta".as_slice()];
        for name in names {
            let source = format!(
                "#!lua name={}\nlocal calls=0;local saved;redis.register_function{{function_name='{}',flags={{'no-writes'}},callback=function(keys,args) calls=calls+1;if args[1] then saved=args[1] end;if args[2]=='fail' then error('retained-expected-error') end;return {{calls,saved}} end}}",
                std::str::from_utf8(name).unwrap(),
                std::str::from_utf8(name).unwrap(),
            );
            let loaded = command(
                &db,
                &waiters,
                &[b"FUNCTION", b"LOAD", source.as_bytes()],
                version,
            );
            assert_eq!(reply(&loaded, version), Frame::Bulk(name));
        }
        let libraries = names.map(|name| {
            library::find(&db, &waiters.scripts.functions, name)
                .unwrap()
                .unwrap()
        });
        let owners = [
            owner(&libraries[0], names[0]),
            owner(&libraries[1], names[1]),
        ];
        let payloads = [65_543usize, 131_089].map(|size| {
            (0..size)
                .map(|index| (index.wrapping_mul(73).wrapping_add(19)) as u8)
                .collect::<Vec<_>>()
        });
        for index in 0..2 {
            let returned = command(
                &db,
                &waiters,
                &[b"FCALL", names[index], b"0", &payloads[index]],
                version,
            );
            assert_eq!(
                reply(&returned, version),
                Frame::Array(vec![Frame::Integer(1), Frame::Bulk(&payloads[index])]),
            );
        }
        // Both libraries remain cached and strongly held. Invoking the second
        // has already pruned the first owner's weak active-list entry.
        for running in &owners {
            assert_released(running);
        }
        for index in 0..2 {
            let current = library::find(&db, &waiters.scripts.functions, names[index])
                .unwrap()
                .unwrap();
            assert!(
                Arc::ptr_eq(&current, &libraries[index]),
                "library VM was replaced"
            );
            assert!(Arc::ptr_eq(&owner(&current, names[index]), &owners[index]));
            let returned = command(&db, &waiters, &[b"FCALL", names[index], b"0"], version);
            assert_eq!(
                reply(&returned, version),
                Frame::Array(vec![Frame::Integer(2), Frame::Bulk(&payloads[index])]),
            );
            assert_released(&owners[index]);
        }
        // An ordinary Lua error still retires host details and keeps the
        // function's accepted Lua-side effects. It must not rerun the body.
        let replacement = b"replacement\0\xff\r\n";
        let failed = command(
            &db,
            &waiters,
            &[b"FCALL", names[1], b"0", replacement, b"fail"],
            version,
        );
        assert!(matches!(reply(&failed, version), Frame::Error(message)
            if message.windows(b"retained-expected-error".len()).any(|part| part == b"retained-expected-error")));
        assert_released(&owners[1]);
        let recovered = command(&db, &waiters, &[b"FCALL_RO", names[1], b"0"], version);
        assert_eq!(
            reply(&recovered, version),
            Frame::Array(vec![Frame::Integer(4), Frame::Bulk(replacement)]),
        );
        assert_released(&owners[1]);
        let stopped = command(&db, &waiters, &[b"FUNCTION", b"STATS"], version);
        assert!(matches!(
            field(&reply(&stopped, version), b"running_script"),
            Frame::NullBulk | Frame::Null
        ));
    }
}

#[test]
fn function_stats_rechecks_completion_before_reading_retired_command() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let scripts = Scripts::default();
        let clients = crate::client::Registry::default();
        let running = Arc::new(Running::default());
        let parts: &[&[u8]] = &[b"FCALL", b"race", b"1", b"key\0\xff", b"argument\0\xff\r\n"];
        let (admission, invocation) = clients.begin_script(true, 0);
        with_args(parts, |args| {
            scripts.track(&running, true, args, "race", admission)
        });
        let mut active = Vec::new();
        assert!(scripts.running_stats(version, &mut active));
        let active = reply(&active, version);
        let snapshot = field(&active, b"running_script");
        assert_eq!(field(snapshot, b"name"), &Frame::Bulk(b"race"));
        assert_eq!(
            field(snapshot, b"command"),
            &Frame::Array(parts.iter().map(|part| Frame::Bulk(part)).collect()),
        );
        std::thread::scope(|scope| {
            let (reached, ready) = mpsc::channel();
            let (release, resume) = mpsc::channel();
            let scripts = &scripts;
            let reader = scope.spawn(move || {
                NEXT_STATS.set(Some(StatsGate { reached, resume }));
                let mut out = Vec::new();
                let observed = scripts.running_stats(version, &mut out);
                (observed, out)
            });
            ready
                .recv_timeout(WATCHDOG)
                .expect("STATS missed its checkpoint");
            drop(invocation);
            assert_eq!(running.0.swap(3, Ordering::AcqRel), 0);
            running.release_function_details();
            // Disconnecting also releases a reader when the controller unwinds.
            drop(release);
            let (observed, out) = reader.join().unwrap();
            assert!(
                !observed && out.is_empty(),
                "finished-stats-serialized-retired-command: observed={observed}, reply={out:?}",
            );
        });
    }
}
