#[cfg(feature = "vector")]
use super::hello;
use super::{Directory, Server, expect};
use nazo_state_server::resp_codec::RespVersion;

#[test]
#[cfg(feature = "vector")]
fn vector_options_and_scores_keep_their_wire_precision() {
    let server = Server::start(None);
    let mut socket = server.connect();
    expect(
        &mut socket,
        &[
            &[b"VADD", b"k", b"VALUES", b"1", b"1", b"m", b"M", b"3", b"M", b"4"],
            &[b"VADD", b"k", b"VALUES", b"1", b"1", b"m", b"M", b"4097"],
            &[b"VADD", b"k", b"VALUES", b"1", b"1", b"m", b"EF", b"0", b"EF", b"1"],
            &[b"VADD", b"k", b"VALUES", b"1", b"1", b"m", b"EF", b"1000001"],
            &[b"VADD", b"k", b"VALUES", b"1", b"1", b"m", b"M", b"4096", b"EF", b"1000000"],
            &[b"VADD", b"v", b"VALUES", b"3", b"-1", b"1", b"1", b"a", b"BIN", b"M", b"4", b"EF", b"1"],
            &[b"VADD", b"v", b"VALUES", b"3", b"-1", b"-1", b"-1", b"b", b"BIN", b"M", b"4"],
        ],
        b"-ERR invalid M\r\n-ERR invalid M\r\n-ERR invalid EF\r\n-ERR invalid EF\r\n:1\r\n:1\r\n:1\r\n",
    );
    hello(&mut socket, RespVersion::Resp3);
    let search: &[&[u8]] = &[
        b"VSIM",
        b"v",
        b"VALUES",
        b"3",
        b"1",
        b"1",
        b"1",
        b"COUNT",
        b"1",
        b"EPSILON",
        b"0.3333333333333333",
        b"WITHSCORES",
    ];
    expect(
        &mut socket,
        &[search, &[b"VLINKS", b"v", b"a"], search],
        b"%1\r\n$1\r\na\r\n,0.6666666567325592\r\n*1\r\n*1\r\n$1\r\nb\r\n%1\r\n$1\r\na\r\n,0.6666666567325592\r\n",
    );
}

#[test]
#[cfg(feature = "vector")]
fn vector_graph_and_member_metadata_survive_sync_and_updates() {
    let disk = Directory::new();
    let server = Server::start_mode(Some(&disk.0), Some("sync"));
    let mut socket = server.connect();
    hello(&mut socket, RespVersion::Resp3);
    expect(&mut socket,&[
        &[b"MULTI"],
        &[b"VADD",b"k",b"VALUES",b"3",b"0",b"1",b"-1",b"a",b"BIN",b"SETATTR",br#"{"n":7}"#],
        &[b"VADD",b"k",b"VALUES",b"3",b"1",b"-1",b"0",b"b",b"BIN"],
        &[b"VSIM",b"k",b"ELE",b"a",b"WITHSCORES",b"WITHATTRIBS",b"FILTER",b".n > 6"],
        &[b"EXEC"],
    ],b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*3\r\n#t\r\n#t\r\n%1\r\n$1\r\na\r\n*2\r\n,1\r\n$7\r\n{\"n\":7}\r\n");
    drop(socket);
    drop(server);
    let server = Server::start_mode(Some(&disk.0), Some("sync"));
    expect(&mut server.connect(),&[
        &[b"VEMB",b"k",b"a"], &[b"VCARD",b"k"], &[b"VGETATTR",b"k",b"a"],
        &[b"VRANGE",b"k",b"(a",b"+"], &[b"VREM",b"k",b"a"],
        &[b"VSIM",b"k",b"ELE",b"b",b"COUNT",b"1"],
    ],b"*3\r\n$2\r\n-1\r\n$1\r\n1\r\n$2\r\n-1\r\n:2\r\n$7\r\n{\"n\":7}\r\n*1\r\n$1\r\nb\r\n:1\r\n*1\r\n$1\r\nb\r\n");
}

#[test]
#[cfg(feature = "vector")]
fn vector_exec_tracks_key_lifecycle_and_filters_before_count() {
    for mode in [None, Some("sync")] {
        let disk = Directory::new();
        let path = mode.map(|_| disk.0.as_path());
        let server = Server::start_mode(path, mode);
        let mut s = server.connect();
        expect(
            &mut s,
            &[
                &[b"MULTI"],
                &[b"VADD", b"k", b"VALUES", b"2", b"1", b"0", b"a"],
                &[b"VCARD", b"k"],
                &[b"EXISTS", b"k"],
                &[b"TYPE", b"k"],
                &[b"TTL", b"k"],
                &[b"GET", b"k"],
                &[b"EXEC"],
            ],
            b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n\
              *6\r\n:1\r\n:1\r\n:1\r\n+vectorset\r\n:-1\r\n-WRONGTYPE Operation against a key holding the wrong kind of value\r\n",
        );
        expect(
            &mut s,
            &[
                &[b"VADD", b"k", b"VALUES", b"2", b"0", b"1", b"b"],
                &[b"MULTI"],
                &[b"VSETATTR", b"k", b"b", br#"{"tag":"hot"}"#],
                &[
                    b"VSIM",
                    b"k",
                    b"VALUES",
                    b"2",
                    b"1",
                    b"0",
                    b"COUNT",
                    b"1",
                    b"TRUTH",
                    b"FILTER",
                    br#".tag == "hot""#,
                ],
                &[b"EXEC"],
            ],
            b":1\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n:1\r\n*1\r\n$1\r\nb\r\n",
        );
        expect(
            &mut s,
            &[
                &[b"MULTI"],
                &[b"EXPIRE", b"k", b"3600"],
                &[b"DEL", b"k"],
                &[b"TYPE", b"k"],
                &[b"VADD", b"k", b"VALUES", b"2", b"0", b"1", b"c"],
                &[b"TTL", b"k"],
                &[b"VCARD", b"k"],
                &[b"EXEC"],
                &[b"VISMEMBER", b"k", b"a"],
                &[b"VISMEMBER", b"k", b"b"],
            ],
            b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n\
              *6\r\n:1\r\n:1\r\n+none\r\n:1\r\n:-1\r\n:1\r\n:0\r\n:0\r\n",
        );
        expect(
            &mut s,
            &[
                &[b"MULTI"],
                &[b"VREM", b"k", b"c"],
                &[b"VDIM", b"k"],
                &[b"VADD", b"k", b"VALUES", b"3", b"1", b"0", b"0", b"d", b"NOQUANT"],
                &[b"VCARD", b"k"],
                &[b"EXEC"],
            ],
            b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*4\r\n:1\r\n-ERR key does not exist\r\n:1\r\n:1\r\n",
        );
        let verify: &[&[&[u8]]] = &[
            &[b"VCARD", b"k"],
            &[b"VDIM", b"k"],
            &[b"VISMEMBER", b"k", b"d"],
        ];
        expect(&mut s, verify, b":1\r\n:3\r\n:1\r\n");
        if mode.is_some() {
            drop(s);
            drop(server);
            let reopened = Server::start_mode(path, mode);
            expect(&mut reopened.connect(), verify, b":1\r\n:3\r\n:1\r\n");
        }
    }
}

#[test]
#[cfg(feature = "vector")]
fn vector_exec_keeps_deadline_and_member_edits_incremental() {
    let disk = Directory::new();
    let start = || Server::start_mode(Some(&disk.0), Some("sync"));
    let server = start();
    let mut s = server.connect();
    let mut a = [0u8; 128 * 4];
    let mut b = a;
    a[..4].copy_from_slice(&1f32.to_le_bytes());
    b[4..8].copy_from_slice(&1f32.to_le_bytes());
    expect(
        &mut s,
        &[
            &[b"VADD", b"src", b"FP32", &a, b"a", b"NOQUANT"],
            &[b"VADD", b"src", b"FP32", &b, b"b", b"NOQUANT"],
            // The first use of a copied image must not require a warming read.
            &[b"COPY", b"src", b"k"],
            &[b"DEL", b"src"],
        ],
        b":1\r\n:1\r\n:1\r\n:1\r\n",
    );
    let wal = || std::fs::metadata(disk.0.join("state.wal")).unwrap().len();
    let before = wal();
    expect(
        &mut s,
        &[
            &[b"MULTI"],
            &[b"VSETATTR", b"k", b"b", b"{}"],
            &[b"PERSIST", b"k"],
            &[b"EXEC"],
        ],
        b"+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n:1\r\n:0\r\n",
    );
    let verify = |s: &mut std::net::TcpStream| {
        expect(
            s,
            &[
                &[b"VSIM", b"k", b"ELE", b"b", b"COUNT", b"2"],
                &[b"VSIM", b"k", b"ELE", b"b", b"COUNT", b"2", b"TRUTH"],
                &[b"VGETATTR", b"k", b"b"],
            ],
            b"*2\r\n$1\r\nb\r\n$1\r\na\r\n*2\r\n$1\r\nb\r\n$1\r\na\r\n$2\r\n{}\r\n",
        );
    };
    verify(&mut s);
    expect(
        &mut s,
        &[
            &[b"MULTI"],
            &[b"EXPIRE", b"k", b"3600"],
            &[b"VSETATTR", b"k", b"a", b"{}"],
            &[b"PERSIST", b"k"],
            &[b"PEXPIRETIME", b"k"],
            &[b"TTL", b"k"],
            &[b"EXEC"],
            &[b"MULTI"],
            &[b"VCARD", b"k"],
            &[b"PEXPIRE", b"k", b"3600000"],
            &[b"EXEC"],
        ],
        b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*5\r\n:1\r\n:1\r\n:1\r\n:-1\r\n:-1\r\n\
          +OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n:2\r\n:1\r\n",
    );
    // Even all three edits together must write less than one FP32 row.
    assert!((1..a.len() as u64).contains(&(wal() - before)));
    drop(s);
    drop(server);
    let reopened = start();
    let mut s = reopened.connect();
    verify(&mut s);
    expect(
        &mut s,
        &[
            &[b"MULTI"],
            &[b"PERSIST", b"k"],
            &[b"VGETATTR", b"k", b"a"],
            &[b"EXEC"],
            &[b"TTL", b"k"],
        ],
        b"+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n:1\r\n$2\r\n{}\r\n:-1\r\n",
    );
    // DBSIZE forces the dynamic scope path.
    expect(
        &mut s,
        &[
            &[b"MULTI"],
            &[b"DBSIZE"],
            &[b"VSETATTR", b"k", b"a", br#"{"n":1}"#],
            &[b"EXPIRE", b"k", b"3600"],
            &[b"EXEC"],
        ],
        b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*3\r\n:1\r\n:1\r\n:1\r\n",
    );
    verify(&mut s);
    // A transfer needs the byte path. Both images must remain searchable.
    expect(
        &mut s,
        &[
            &[b"MULTI"],
            &[b"VSETATTR", b"k", b"a", b"{}"],
            &[b"COPY", b"k", b"dst"],
            &[b"EXEC"],
            &[b"VSIM", b"dst", b"ELE", b"b", b"COUNT", b"2"],
        ],
        b"+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n:1\r\n:1\r\n*2\r\n$1\r\nb\r\n$1\r\na\r\n",
    );
    verify(&mut s);
}

#[test]
#[cfg(feature = "vector")]
fn vector_exec_reports_staged_attributes_and_hides_stale_links() {
    use super::{Frame, Limits, decode, request};

    let server = Server::start(None);
    let mut s = server.connect();
    expect(
        &mut s,
        &[
            &[b"VADD", b"v", b"VALUES", b"2", b"1", b"0", b"a"],
            &[b"VADD", b"v", b"VALUES", b"2", b"0", b"1", b"b"],
            &[b"VLINKS", b"v", b"a"],
            &[b"MULTI"],
            &[b"VSETATTR", b"v", b"b", b"{}"],
            &[b"VINFO", b"v"],
            &[b"VADD", b"v", b"VALUES", b"2", b"0", b"-1", b"b"],
            &[b"VLINKS", b"v", b"a"],
            &[b"VINFO", b"v"],
            &[b"VREM", b"v", b"b"],
            &[b"VLINKS", b"v", b"a"],
            &[b"VINFO", b"v"],
        ],
        b":1\r\n:1\r\n*1\r\n*1\r\n$1\r\nb\r\n+OK\r\n\
          +QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n",
    );
    let bytes = request(&mut s, RespVersion::Resp2, &[b"EXEC"]);
    let (Frame::Array(rows), _) = decode(&bytes, RespVersion::Resp2, Limits::default())
        .unwrap()
        .unwrap()
    else {
        panic!("expected EXEC replies");
    };
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[0], Frame::Integer(1));
    assert_eq!(rows[2], Frame::Integer(0));
    assert_eq!(rows[5], Frame::Integer(1));
    for i in [3, 6] {
        assert_eq!(rows[i], Frame::Array(vec![Frame::Array(vec![])]));
    }
    for (i, count) in [(1, 1), (4, 1), (7, 0)] {
        let Frame::Array(info) = &rows[i] else {
            panic!("expected VINFO fields");
        };
        assert!(
            info.as_chunks::<2>()
                .0
                .contains(&[Frame::Simple(b"attributes-count"), Frame::Integer(count)])
        );
    }
}

#[test]
#[cfg(feature = "vector")]
fn vector_exec_persist_after_recreation_does_not_revive_expired_members() {
    let disk = Directory::new();
    let start = || Server::start_mode(Some(&disk.0), Some("sync"));
    let server = start();
    let mut s = server.connect();
    for key in [b"same".as_slice(), b"changed"] {
        expect(
            &mut s,
            &[
                &[b"VADD", key, b"VALUES", b"2", b"1", b"0", b"old"],
                &[b"PEXPIRE", key, b"1"],
            ],
            b":1\r\n:1\r\n",
        );
    }
    drop(s);
    drop(server);
    std::thread::sleep(std::time::Duration::from_millis(20));

    let server = start();
    let mut s = server.connect();
    let verify = |s: &mut std::net::TcpStream| {
        for key in [b"same".as_slice(), b"changed"] {
            expect(
                s,
                &[
                    &[b"PTTL", key],
                    &[b"VCARD", key],
                    &[b"VISMEMBER", key, b"old"],
                    &[b"VGETATTR", key, b"new"],
                ],
                b":-1\r\n:1\r\n:0\r\n$2\r\n{}\r\n",
            );
        }
    };
    expect(
        &mut s,
        &[
            &[b"VCARD", b"same"],
            &[b"VCARD", b"changed"],
            &[b"MULTI"],
            &[b"VADD", b"same", b"VALUES", b"2", b"0", b"1", b"new"],
            &[b"VADD", b"changed", b"VALUES", b"3", b"0", b"1", b"0", b"new"],
            &[b"PEXPIRE", b"same", b"1000"],
            &[b"PEXPIRE", b"changed", b"1000"],
            &[b"EXEC"],
            &[b"MULTI"],
            &[b"PERSIST", b"same"],
            &[b"VSETATTR", b"same", b"new", b"{}"],
            &[b"PERSIST", b"changed"],
            &[b"VSETATTR", b"changed", b"new", b"{}"],
            &[b"EXEC"],
        ],
        b":0\r\n:0\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*4\r\n:1\r\n:1\r\n:1\r\n:1\r\n\
          +OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*4\r\n:1\r\n:1\r\n:1\r\n:1\r\n",
    );
    verify(&mut s);
    drop(s);
    drop(server);
    // Replay after both deadlines have passed. Only the new generations persisted.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let reopened = start();
    verify(&mut reopened.connect());
}

#[test]
fn wide_requests_and_distinct_keys_preserve_pipelining() {
    for mode in [None, Some("sync")] {
        let disk = Directory::new();
        let server = Server::start_mode(mode.map(|_| disk.0.as_path()), mode);
        let mut s = server.connect();
        let keys = (0..160)
            .map(|i| format!("k{i}").into_bytes())
            .collect::<Vec<_>>();
        let mut write_many = vec![&b"MSET"[..]];
        for key in &keys {
            write_many.extend([key.as_slice(), b"x"]);
        }
        expect(
            &mut s,
            &[&write_many, &[b"PING"], &[b"GET", b"k0"]],
            b"+OK\r\n+PONG\r\n$1\r\nx\r\n",
        );
        for verb in [b"MGET".as_slice(), b"EXISTS", b"DEL"] {
            let mut req = vec![verb];
            req.extend(keys.iter().map(Vec::as_slice));
            let mut expected = if verb == b"MGET" {
                let mut values = b"*160\r\n".to_vec();
                for _ in &keys {
                    values.extend(b"$1\r\nx\r\n");
                }
                values
            } else {
                b":160\r\n".to_vec()
            };
            expected.extend(b"+PONG\r\n");
            expect(&mut s, &[&req, &[b"PING"]], &expected);
        }
        let mut write = vec![&b"MSET"[..]];
        for key in &keys {
            write.extend([b"x", key.as_slice()]);
        }
        let mut get = vec![&b"MGET"[..]];
        get.extend(std::iter::repeat_n(&b"x"[..], 160));
        let mut expected = b"+OK\r\n*160\r\n".to_vec();
        for _ in 0..160 {
            expected.extend(b"$4\r\nk159\r\n");
        }
        expect(&mut s, &[&write, &get], &expected);
        #[cfg(feature = "vector")]
        {
            let mut add = vec![&b"VADD"[..], b"v", b"VALUES", b"128"];
            add.extend(std::iter::repeat_n(&b"1"[..], 128));
            add.push(b"m");
            expect(&mut s, &[&add, &[b"VDIM", b"v"]], b":1\r\n:128\r\n");
        }
        let mut overflow = server.connect();
        use std::io::Write;
        write!(overflow, "*{}\r\n", crate::limits::MAX_COMMAND_ARGS + 1).unwrap();
        let err = super::message(&mut overflow, RespVersion::Resp2);
        assert!(err.starts_with(b"-ERR Protocol error:"));
    }
}

#[test]
#[cfg(feature = "vector")]
fn copied_vector_read_preserves_search_and_watch() {
    let server = Server::start_mode(None, None);
    let mut s = server.connect();
    let mut reader = server.connect();
    expect(
        &mut s,
        &[
            &[
                b"VADD", b"src", b"VALUES", b"2", b"1", b"0", b"a", b"NOQUANT",
            ],
            &[
                b"VADD", b"src", b"VALUES", b"2", b"0", b"1", b"b", b"NOQUANT",
            ],
            &[b"COPY", b"src", b"dst"],
            &[b"WATCH", b"dst"],
        ],
        b":1\r\n:1\r\n:1\r\n+OK\r\n",
    );
    expect(
        &mut reader,
        &[
            &[b"VCARD", b"dst"],
            &[b"VSIM", b"dst", b"VALUES", b"2", b"0", b"1", b"COUNT", b"2"],
        ],
        b":2\r\n*2\r\n$1\r\nb\r\n$1\r\na\r\n",
    );
    expect(
        &mut s,
        &[&[b"MULTI"], &[b"PING"], &[b"EXEC"]],
        b"+OK\r\n+QUEUED\r\n*1\r\n+PONG\r\n",
    );
}

#[test]
#[cfg(feature = "vector")]
fn vector_exec_missing_search_keeps_resp3_array_after_last_removal() {
    let server = Server::start(None);
    let mut s = server.connect();
    hello(&mut s, RespVersion::Resp3);
    let search: &[&[u8]] = &[b"VSIM", b"v", b"VALUES", b"2", b"1", b"0", b"WITHSCORES"];
    expect(
        &mut s,
        &[
            &[b"VADD", b"v", b"VALUES", b"2", b"1", b"0", b"a"],
            &[b"MULTI"],
            &[b"VREM", b"v", b"a"],
            search,
            &[b"EXEC"],
            search,
        ],
        b"#t\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n#t\r\n*0\r\n*0\r\n",
    );
}

#[test]
#[cfg(feature = "vector")]
fn vector_created_after_a_string_in_exec_uses_incremental_edits() {
    let disk = Directory::new();
    let start = || Server::start_mode(Some(&disk.0), Some("sync"));
    let server = start();
    let mut s = server.connect();
    let mut row = [0; 512];
    row[..4].copy_from_slice(&1f32.to_le_bytes());
    expect(
        &mut s,
        &[
            &[b"MULTI"],
            &[b"SET", b"v", b"x"],
            &[b"DEL", b"v"],
            &[b"VADD", b"v", b"FP32", &row, b"a", b"NOQUANT"],
            &[b"EXEC"],
        ],
        b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*3\r\n+OK\r\n:1\r\n:1\r\n",
    );
    let wal = || std::fs::metadata(disk.0.join("state.wal")).unwrap().len();
    let before = wal();
    expect(&mut s, &[&[b"VSETATTR", b"v", b"a", b"{}"]], b":1\r\n");
    assert!((1..row.len() as u64).contains(&(wal() - before)));
    drop(s);
    drop(server);
    let reopened = start();
    expect(
        &mut reopened.connect(),
        &[&[b"VGETATTR", b"v", b"a"]],
        b"$2\r\n{}\r\n",
    );
}
