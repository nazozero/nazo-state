use crate::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};
use nazo_state::ByteStore;

fn frames(connection: &mut EmbeddedConnection<'_, '_>) -> Vec<(u64, String, String)> {
    let mut bytes = Vec::new();
    loop {
        let batch = connection.drain_pushes().unwrap();
        if batch.is_empty() {
            break;
        }
        bytes.extend(batch);
    }
    String::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| {
            let (_, rest) = line.split_once(" [").unwrap();
            let (header, args) = rest.split_once("] ").unwrap();
            let (database, source) = header.split_once(' ').unwrap();
            (
                database.parse().unwrap(),
                source.to_owned(),
                args.to_owned(),
            )
        })
        .collect()
}
#[test]
fn monitor_observes_nested_commands_and_leaves_on_reset() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut c = runtime.connect(version);
        let mut m = runtime.connect(version);
        assert_eq!(m.command(&[b"MONITOR"]).unwrap(), b"+OK\r\n");
        c.command(&[b"SET", b"line\0\"\\\n", b"value\t\r\n\x01\xff"])
            .unwrap();
        c.command(&[b"GET", b"line\0\"\\\n"]).unwrap();
        c.command(&[b"SET"]).unwrap();
        c.command(&[b"unknown-command"]).unwrap();
        c.command(&[b"CONFIG", b"GET", b"maxmemory"]).unwrap();
        c.command(&[b"AUTH", b"top-secret"]).unwrap();
        let observed = frames(&mut m);
        assert_eq!(
            observed
                .iter()
                .map(|row| row.2.as_str())
                .collect::<Vec<_>>(),
            vec![
                r#""SET" "line\x00\"\\\n" "value\t\r\n\x01\xff""#,
                r#""GET" "line\x00\"\\\n""#,
                r#""AUTH" "(redacted)""#
            ]
        );
        c.command(&[b"SELECT", b"2"]).unwrap();
        c.command(&[b"SET", b"selected", b"v"]).unwrap();
        c.command(&[b"SELECT", b"0"]).unwrap();
        assert_eq!(
            frames(&mut m).iter().map(|row| row.0).collect::<Vec<_>>(),
            vec![2, 2, 0]
        );
        c.command(&[b"MULTI"]).unwrap();
        c.command(&[b"SET", b"queued", b"v"]).unwrap();
        c.command(&[b"GET", b"queued"]).unwrap();
        assert_eq!(
            frames(&mut m)
                .iter()
                .map(|row| row.2.as_str())
                .collect::<Vec<_>>(),
            vec![r#""MULTI""#]
        );
        c.command(&[b"EXEC"]).unwrap();
        assert_eq!(
            frames(&mut m)
                .iter()
                .map(|row| row.2.as_str())
                .collect::<Vec<_>>(),
            vec![r#""SET" "queued" "v""#, r#""GET" "queued""#, r#""EXEC""#]
        );

        c.command(&[b"MULTI"]).unwrap();
        c.command(&[b"MONITOR"]).unwrap();
        assert_eq!(
            c.command(&[b"EXEC"]).unwrap(),
            b"*1\r\n-ERR MONITOR isn't allowed for DENY BLOCKING client\r\n"
        );
        frames(&mut m);
        assert!(m.command(&[b"MONITOR"]).unwrap().is_empty());
        assert_eq!(m.command(&[b"RESET"]).unwrap(), b"+RESET\r\n");
        c.command(&[b"SET", b"unobserved", b"v"]).unwrap();
        assert!(m.drain_pushes().unwrap().is_empty());
    }
}
#[test]
fn monitor_command_order_agrees_with_concurrent_read_results() {
    let (done, receive) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        const COUNT: usize = 1500;
        let store = ByteStore::new(16);
        let runtime = EmbeddedCommands::memory(&store);
        let mut m = runtime.connect(RespVersion::Resp2);
        runtime
            .connect(RespVersion::Resp2)
            .command(&[b"SET", b"ordered", b"0"])
            .unwrap();
        m.command(&[b"MONITOR"]).unwrap();
        let actual = std::thread::scope(|scope| {
            let writer = scope.spawn(|| {
                let mut c = runtime.connect(RespVersion::Resp2);
                for i in 1..=COUNT {
                    c.command(&[b"SET", b"ordered", i.to_string().as_bytes()])
                        .unwrap();
                }
            });
            let reader = scope.spawn(|| {
                let mut c = runtime.connect(RespVersion::Resp2);
                (0..COUNT)
                    .map(|_| {
                        let raw = c.command(&[b"GET", b"ordered"]).unwrap();
                        String::from_utf8(raw)
                            .unwrap()
                            .lines()
                            .nth(1)
                            .unwrap()
                            .parse::<usize>()
                            .unwrap()
                    })
                    .collect::<Vec<_>>()
            });
            writer.join().unwrap();
            reader.join().unwrap()
        });
        let mut last = 0;
        let mut replay = Vec::new();
        for (_, _, args) in frames(&mut m) {
            if let Some(value) = args.strip_prefix("\"SET\" \"ordered\" \"") {
                last = value.trim_end_matches('"').parse().unwrap();
            } else if args == "\"GET\" \"ordered\"" {
                replay.push(last);
            }
        }
        let differences = actual.iter().zip(&replay).filter(|(a, b)| a != b).count();
        eprintln!(
            "MONITOR concurrent ordering: {} reads, {} causal inversions",
            actual.len(),
            differences
        );
        assert_eq!(actual.len(), replay.len());
        assert_eq!(differences, 0);
        done.send(()).unwrap();
    });
    receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("MONITOR lost a contended admission wake");
    worker.join().unwrap();
}
#[test]
fn monitor_admission_releases_blocking_commands() {
    let (done, receive) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut monitor = runtime.connect(RespVersion::Resp2);
        let mut control = runtime.connect(RespVersion::Resp2);
        assert_eq!(monitor.command(&[b"MONITOR"]).unwrap(), b"+OK\r\n");
        std::thread::scope(|scope| {
            let blocked = scope.spawn(|| {
                runtime
                    .connect(RespVersion::Resp2)
                    .command(&[b"BLPOP", b"pending", b"2"])
                    .unwrap()
            });
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
            loop {
                if frames(&mut monitor)
                    .iter()
                    .any(|event| event.2.starts_with("\"BLPOP\""))
                {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "BLPOP never entered MONITOR"
                );
                std::thread::yield_now();
            }
            assert_eq!(
                control.command(&[b"RPUSH", b"pending", b"value"]).unwrap(),
                b":1\r\n"
            );
            assert_eq!(
                blocked.join().unwrap(),
                b"*2\r\n$7\r\npending\r\n$5\r\nvalue\r\n"
            );
        });

        done.send(()).unwrap();
    });
    receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("monitor admission blocked a command's wake");
    worker.join().unwrap();
}
