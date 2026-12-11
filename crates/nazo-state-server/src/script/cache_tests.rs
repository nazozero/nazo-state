use super::*;

fn command(cache: &Scripts, arguments: &[&[u8]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut spans = Vec::new();
    for argument in arguments {
        let start = bytes.len();
        bytes.extend_from_slice(argument);
        spans.push((start, bytes.len()));
    }
    let mut out = Vec::new();
    script_command(cache, Args::from_spans(&bytes, &spans), &mut out);
    out
}

fn exists(cache: &Scripts, hash: &str) -> bool {
    // SCRIPT EXISTS observes membership without changing LRU recency.
    match command(cache, &[b"SCRIPT", b"EXISTS", hash.as_bytes()]).as_slice() {
        b"*1\r\n:1\r\n" => true,
        b"*1\r\n:0\r\n" => false,
        other => panic!("unexpected SCRIPT EXISTS response: {other:?}"),
    }
}

#[test]
fn eval_recency_and_load_pinning_preserve_eviction_and_flush_lifetimes() {
    let cache = Scripts::default();
    let pinned = b"return 'explicitly-loaded'";
    let pinned_hash = digest(pinned);
    assert_eq!(
        command(&cache, &[b"SCRIPT", b"LOAD", pinned]),
        format!("$40\r\n{pinned_hash}\r\n").as_bytes()
    );
    let code: Vec<_> = (0..502)
        .map(|i| format!("return {i}").into_bytes())
        .collect();
    let hashes: Vec<_> = code.iter().map(|body| digest(body)).collect();
    // Populate the cache admission boundary directly: compiling 500 separate
    // VMs is unrelated to the recency/pinning behavior under examination.
    for (hash, body) in hashes.iter().zip(&code).take(500) {
        cache.remember(hash, body, false);
    }
    for _ in 0..2 {
        cache.remember(&hashes[0], &code[0], false);
    }
    // A real SCRIPT LOAD promotes an existing EVAL entry. A later EVAL of
    // that source must not make it eligible for eviction again.
    assert_eq!(
        command(&cache, &[b"SCRIPT", b"LOAD", &code[1]]),
        format!("$40\r\n{}\r\n", hashes[1]).as_bytes()
    );
    cache.remember(&hashes[1], &code[1], false);
    cache.remember(&hashes[500], &code[500], false);
    for hash in [&hashes[0], &hashes[1], &hashes[2], &hashes[500]] {
        assert!(exists(&cache, hash));
    }
    cache.remember(&hashes[501], &code[501], false);
    assert!(!exists(&cache, &hashes[2]));
    for hash in [&pinned_hash, &hashes[0], &hashes[1], &hashes[3]] {
        assert!(exists(&cache, hash));
    }
    for i in 502..1002 {
        let body = format!("return {i}");
        cache.remember(&digest(body.as_bytes()), body.as_bytes(), false);
    }
    assert!(!exists(&cache, &hashes[0]));
    assert!(!exists(&cache, &hashes[501]));
    assert!(exists(&cache, &hashes[1]));
    assert!(exists(&cache, &pinned_hash));
    let retained = cache.lookup(hashes[1].as_bytes()).unwrap();
    let weak = Arc::downgrade(&retained);
    assert_eq!(&*retained, code[1].as_slice());
    assert_eq!(
        command(&cache, &[b"SCRIPT", b"FLUSH", b"invalid"]),
        b"-ERR SCRIPT FLUSH only support SYNC|ASYNC option\r\n"
    );
    assert!(exists(&cache, &hashes[1]));
    assert_eq!(command(&cache, &[b"SCRIPT", b"FLUSH", b"SYNC"]), b"+OK\r\n");
    assert!(!exists(&cache, &hashes[1]));
    assert!(!exists(&cache, &pinned_hash));
    assert!(cache.lookup(hashes[1].as_bytes()).is_none());
    // A lookup already handed to a caller remains valid through FLUSH. The
    // cache itself must not retain that source after the caller releases it.
    assert_eq!(&*retained, code[1].as_slice());
    assert!(weak.upgrade().is_some());
    drop(retained);
    assert!(weak.upgrade().is_none());
    assert_eq!(
        command(&cache, &[b"SCRIPT", b"FLUSH", b"ASYNC"]),
        b"+OK\r\n"
    );
}

#[test]
fn script_cache_admission_distinguishes_compile_and_runtime_errors() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = nazo_state::ByteStore::new(4);
        let runtime = crate::EmbeddedCommands::memory(&store);
        let mut connection = runtime.connect(version);
        let body = b"return 41";
        let hash = digest(body);
        for _ in 0..2 {
            assert_eq!(
                connection.command(&[b"EVAL", body, b"0"]).unwrap(),
                b":41\r\n"
            );
        }
        assert_eq!(
            connection
                .command(&[b"SCRIPT", b"EXISTS", hash.as_bytes()])
                .unwrap(),
            b"*1\r\n:1\r\n"
        );
        for invalid in [b"return )".as_slice(), b"\x1bLua".as_slice()] {
            let invalid_hash = digest(invalid);
            for args in [
                &[b"EVAL".as_slice(), invalid, b"0"][..],
                &[b"SCRIPT".as_slice(), b"LOAD", invalid][..],
            ] {
                let reply = connection.command(args).unwrap();
                assert!(
                    reply.starts_with(b"-ERR Error compiling script (new function): "),
                    "{reply:?}"
                );
                assert_eq!(
                    connection
                        .command(&[b"SCRIPT", b"EXISTS", invalid_hash.as_bytes()])
                        .unwrap(),
                    b"*1\r\n:0\r\n"
                );
            }
        }
        let failing = b"redis.call('SET', 'cache-error-key', 'kept'); error('cache-stop')";
        let failing_hash = digest(failing);
        for _ in 0..2 {
            let reply = connection.command(&[b"EVAL", failing, b"0"]).unwrap();
            assert!(reply.starts_with(b"-ERR "), "{reply:?}");
            assert!(
                String::from_utf8_lossy(&reply).contains("cache-stop"),
                "{reply:?}"
            );
            assert_eq!(
                connection
                    .command(&[b"SCRIPT", b"EXISTS", failing_hash.as_bytes()])
                    .unwrap(),
                b"*1\r\n:1\r\n"
            );
            assert_eq!(
                connection.command(&[b"GET", b"cache-error-key"]).unwrap(),
                b"$4\r\nkept\r\n"
            );
        }
        assert_eq!(
            connection.command(&[b"SCRIPT", b"LOAD", body]).unwrap(),
            format!("$40\r\n{hash}\r\n").as_bytes()
        );
        assert_eq!(
            connection.command(&[b"EVAL", body, b"0"]).unwrap(),
            b":41\r\n"
        );
        assert_eq!(
            connection.command(&[b"SCRIPT", b"FLUSH", b"SYNC"]).unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(
            connection
                .command(&[b"EVALSHA", hash.as_bytes(), b"0"])
                .unwrap(),
            b"-NOSCRIPT No matching script. Please use EVAL.\r\n"
        );
        assert_eq!(
            connection
                .command(&[b"SCRIPT", b"EXISTS", failing_hash.as_bytes()])
                .unwrap(),
            b"*1\r\n:0\r\n"
        );
        assert_eq!(
            connection.command(&[b"GET", b"cache-error-key"]).unwrap(),
            b"$4\r\nkept\r\n"
        );
    }
}
