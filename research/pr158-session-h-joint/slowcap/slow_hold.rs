use super::*;
use crate::embedded::EmbeddedCommands;
use std::sync::mpsc::{self, Receiver, SyncSender};

type Hook = (SyncSender<()>, Receiver<()>);
thread_local! {static HOLD:RefCell<Option<Hook>>=const{RefCell::new(None)};}
pub(super) fn before_publish() {
    if let Some((prepared, go)) = HOLD.take() {
        prepared.send(()).unwrap();
        go.recv_timeout(Duration::from_secs(10))
            .expect("CONFIG must be able to run before publication");
    }
}
#[test]
fn shrink_during_log_preparation() {
    let db = nazo_state::ByteStore::new(64);
    let service = EmbeddedCommands::memory(&db);
    let mut manager = service.connect(RespVersion::Resp2);
    assert_eq!(
        manager
            .command(&[
                b"CONFIG",
                b"SET",
                b"slowlog-max-len",
                b"8",
                b"slowlog-log-slower-than",
                b"0"
            ])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        manager.command(&[b"SLOWLOG", b"RESET"]).unwrap(),
        b"+OK\r\n"
    );
    let (ready_tx, ready_rx) = mpsc::sync_channel(0);
    let (go_tx, go_rx) = mpsc::sync_channel(0);
    let mut setter = service.connect(RespVersion::Resp2);
    let (configured, after_config, reply) = std::thread::scope(|scope| {
        let handle = scope.spawn(move || {
            HOLD.set(Some((ready_tx, go_rx)));
            setter.command(&[b"SET", b"sample", b"value"]).unwrap()
        });
        ready_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let configured = manager
            .command(&[b"CONFIG", b"SET", b"slowlog-max-len", b"0"])
            .unwrap();
        let after_config = manager.command(&[b"SLOWLOG", b"LEN"]).unwrap();
        go_tx.send(()).unwrap();
        (configured, after_config, handle.join().unwrap())
    });
    let observed = manager.command(&[b"SLOWLOG", b"LEN"]).unwrap();
    let value = manager.command(&[b"GET", b"sample"]).unwrap();
    println!(
        "CONFIG={configured:?}, LEN_after_CONFIG={after_config:?}, SET={reply:?}, LEN_after_SET={observed:?}, GET={value:?}"
    );
    assert_eq!(configured, b"+OK\r\n");
    assert_eq!(after_config, b":0\r\n");
    assert_eq!(reply, b"+OK\r\n");
    assert_eq!(value, b"$5\r\nvalue\r\n");
    assert_eq!(observed, b":0\r\n");
}

#[test]
fn retained_slots() {
    let stats = Stats::default();
    stats.configure(Options {
        slow_len: 128,
        ..Options::default()
    });
    let record = Record::new(1);
    let add = || {
        stats.slow_entry(
            &record,
            Args::from_spans(b"GETk", &[(0, 3), (3, 4)]),
            1,
            None,
        )
    };
    for _ in 0..128 {
        add()
    }
    let before = stats.slow.lock().unwrap().capacity();
    for _ in 0..128 {
        add()
    }
    let q = stats.slow.lock().unwrap();
    let ids = q.iter().map(|e| e.id).collect::<Vec<_>>();
    assert_eq!(ids, (128..256).rev().collect::<Vec<_>>());
    println!(
        "capacity_full={before} capacity_steady={} retained={} entry_bytes={} newest={} oldest={}",
        q.capacity(),
        q.len(),
        std::mem::size_of::<Slow>(),
        ids[0],
        ids[127]
    );
}

thread_local! { pub(crate) static METADATA: Cell<usize> = const {Cell::new(0)}; }
#[test]
fn record_work_for_whole_commands() {
    let db = nazo_state::ByteStore::new(16);
    let app = EmbeddedCommands::memory(&db);
    let mut client = app.connect(RespVersion::Resp2);
    let argv: &[(&[&[u8]], &[u8])] = &[
        (&[b"SET", b"x", b"v"], b"+OK\r\n"),
        (&[b"GET", b"x"], b"$1\r\nv\r\n"),
        (&[b"MGET", b"x", b"absent"], b"*2\r\n$1\r\nv\r\n$-1\r\n"),
    ];
    for threshold in [b"10000".as_slice(), b"-1", b"0"] {
        assert_eq!(
            client
                .command(&[
                    b"CONFIG",
                    b"SET",
                    b"slowlog-log-slower-than",
                    threshold,
                    b"slowlog-max-len",
                    b"256"
                ])
                .unwrap(),
            b"+OK\r\n"
        );
        for &(words, reply) in argv {
            assert_eq!(client.command(words).unwrap(), reply);
        }
        assert_eq!(client.command(&[b"SLOWLOG", b"RESET"]).unwrap(), b"+OK\r\n");
        for &(words, reply) in argv {
            METADATA.set(0);
            for _ in 0..64 {
                assert_eq!(client.command(words).unwrap(), reply);
            }
            println!(
                "threshold={} command={} completed=64 metadata_calls={}",
                String::from_utf8_lossy(threshold),
                String::from_utf8_lossy(words[0]),
                METADATA.get()
            );
        }
        let len = client.command(&[b"SLOWLOG", b"LEN"]).unwrap();
        println!(
            "threshold={} retained={:?}",
            String::from_utf8_lossy(threshold),
            len
        );
        if threshold == b"-1" {
            assert_eq!(len, b":0\r\n");
        }
        if threshold == b"0" {
            // RESET itself is recorded at threshold 0, following the clear.
            assert_eq!(len, b":193\r\n");
            let records = client.command(&[b"SLOWLOG", b"GET", b"-1"]).unwrap();
            let dump = String::from_utf8_lossy(&records);
            for (cmd, n) in [("SET", 64), ("GET", 64), ("MGET", 64), ("RESET", 1)] {
                assert_eq!(dump.matches(&format!("\r\n{}\r\n", cmd)).count(), n);
            }
            println!("threshold=0 logged SET=64 GET=64 MGET=64 RESET=1");
        }
    }
}
