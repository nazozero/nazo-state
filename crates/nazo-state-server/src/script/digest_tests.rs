use super::*;

fn with_args<R>(parts: &[&[u8]], run: impl FnOnce(Args<'_>) -> R) -> R {
    let mut bytes = Vec::new();
    let mut spans = Vec::new();
    for part in parts {
        let start = bytes.len();
        bytes.extend_from_slice(part);
        spans.push((start, bytes.len()));
    }
    run(Args::from_spans(&bytes, &spans))
}

fn command(cache: &Scripts, parts: &[&[u8]]) -> Vec<u8> {
    with_args(parts, |args| {
        let mut out = Vec::new();
        script_command(cache, args, &mut out);
        out
    })
}

fn prepare(cache: &Scripts, verb: &[u8], code_or_hash: &[u8]) -> Result<Prepared, Vec<u8>> {
    with_args(&[verb, code_or_hash, b"0"], |args| {
        let mut out = Vec::new();
        Prepared::new(cache, args, None, &mut out).ok_or(out)
    })
}

fn canonical(source: &[u8]) -> String {
    format!("{:x}", Sha1::digest(source))
}

fn assert_cache_invariants(scripts: &Scripts) {
    let cache = scripts.cache.lock().unwrap();
    for (hash, source) in &cache.source {
        assert_eq!(hash, &canonical(source));
        assert_eq!(hash.len(), 40);
        assert!(
            hash.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
    }
    assert!(cache.lru.len() <= 500);
    assert_eq!(
        cache
            .lru
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        cache.lru.len()
    );
    assert!(cache.lru.iter().all(|hash| cache.source.contains_key(hash)));
}

#[test]
fn full_source_hash_and_case_insensitive_evalsha_keep_the_canonical_name() {
    const SOURCE: &[u8] =
        b"#!lua flags=no-writes\n-- raw digest includes header and comment\nreturn 17";
    // Independently frozen SHA1 of the complete source bytes, including header.
    const SHA: &str = "280c3f225cd0ae3550c2752589309d85896b1697";
    let cache = Scripts::default();
    assert_eq!(canonical(SOURCE), SHA);
    assert_eq!(
        command(&cache, &[b"SCRIPT", b"LOAD", SOURCE]),
        format!("$40\r\n{SHA}\r\n").as_bytes()
    );
    let upper = SHA.to_ascii_uppercase();
    let mixed: Vec<_> = SHA
        .bytes()
        .enumerate()
        .map(|(i, b)| {
            if i % 2 == 0 {
                b.to_ascii_uppercase()
            } else {
                b
            }
        })
        .collect();
    for raw in [SHA.as_bytes(), upper.as_bytes(), &mixed] {
        for verb in [b"EVALSHA".as_slice(), b"eVaLsHa_Ro"] {
            let prepared = prepare(&cache, verb, raw).unwrap();
            assert_eq!(prepared.name, SHA);
            assert!(prepared.read_only);
            assert!(prepared.flags.readonly());
            assert!(matches!(&prepared.program, Program::Eval(..)));
        }
    }
    // EXISTS retains its original exact-key rule; only EVALSHA normalizes case.
    assert_eq!(
        command(
            &cache,
            &[b"SCRIPT", b"EXISTS", SHA.as_bytes(), upper.as_bytes()]
        ),
        b"*2\r\n:1\r\n:0\r\n"
    );
    let stored = cache.cache.lock().unwrap().source[SHA].clone();
    assert_eq!(stored.as_ref(), SOURCE);
    assert_cache_invariants(&cache);
}

#[test]
fn misses_and_invalid_loads_do_not_publish_or_rekey_cached_source() {
    let cache = Scripts::default();
    let valid = b"return 5";
    let hash = canonical(valid);
    assert!(command(&cache, &[b"SCRIPT", b"LOAD", valid]).starts_with(b"$40\r\n"));
    for raw in [
        b"".as_slice(),
        b"0",
        b"0000000000000000000000000000000000000000",
        b"not-a-hash",
        b"\xff",
    ] {
        let reply = match prepare(&cache, b"EVALSHA", raw) {
            Err(reply) => reply,
            Ok(_) => panic!("missing digest produced a program"),
        };
        assert_eq!(reply, b"-NOSCRIPT No matching script. Please use EVAL.\r\n");
    }
    for source in [b"local =".as_slice(), b"#!lua flags=unknown-flag\nreturn 1"] {
        assert!(command(&cache, &[b"SCRIPT", b"LOAD", source]).starts_with(b"-ERR "));
        assert!(
            !cache
                .cache
                .lock()
                .unwrap()
                .source
                .contains_key(&canonical(source))
        );
    }
    let current = cache.cache.lock().unwrap();
    assert_eq!(current.source.len(), 1);
    assert_eq!(current.source[&hash].as_ref(), valid);
    assert!(current.lru.is_empty());
    drop(current);
    assert_cache_invariants(&cache);
}

#[test]
fn promotion_pinning_eviction_and_flush_preserve_source_digest_pairs() {
    let cache = Scripts::default();
    let pinned = b"return 99999";
    let pinned_hash = canonical(pinned);
    assert!(command(&cache, &[b"SCRIPT", b"LOAD", pinned]).starts_with(b"$40\r\n"));
    // Fill the existing cache's valid EVAL entry contract without constructing
    // 500 unrelated VMs. The actual lookup and pin transitions below use the
    // unchanged preparation and SCRIPT command paths.
    let source: Vec<_> = (0..503)
        .map(|i| format!("return {i}").into_bytes())
        .collect();
    let hashes: Vec<_> = source.iter().map(|source| canonical(source)).collect();
    for i in 0..500 {
        cache.remember(&hashes[i], &source[i], false);
    }
    assert_eq!(
        prepare(
            &cache,
            b"EVALSHA",
            hashes[0].to_ascii_uppercase().as_bytes()
        )
        .unwrap()
        .name,
        hashes[0]
    );
    cache.remember(&hashes[500], &source[500], false);
    {
        let current = cache.cache.lock().unwrap();
        assert!(!current.source.contains_key(&hashes[1]));
        assert!(current.source.contains_key(&hashes[0]));
        assert!(current.source.contains_key(&pinned_hash));
        assert_eq!(current.lru.len(), 500);
    }
    assert!(command(&cache, &[b"SCRIPT", b"LOAD", &source[0]]).starts_with(b"$40\r\n"));
    cache.remember(&hashes[501], &source[501], false);
    cache.remember(&hashes[502], &source[502], false);
    {
        let current = cache.cache.lock().unwrap();
        assert!(!current.source.contains_key(&hashes[2]));
        assert!(current.source.contains_key(&hashes[0]));
        assert!(!current.lru.contains(&hashes[0]));
        assert!(current.source.contains_key(&pinned_hash));
    }
    assert_cache_invariants(&cache);
    assert_eq!(command(&cache, &[b"SCRIPT", b"FLUSH"]), b"+OK\r\n");
    let current = cache.cache.lock().unwrap();
    assert!(current.source.is_empty());
    assert!(current.lru.is_empty());
}

#[test]
fn prepared_sha_name_survives_flush_and_matches_eval_error_bytes() {
    const SOURCE: &[u8] = b"error('canonical-name-probe')";
    const SHA: &str = "f56ed1b1e2bc3a424ecac72ceb4cf4367caf6bac";
    let db = crate::Memory::default();
    let waiters = Waiters::default();
    assert_eq!(canonical(SOURCE), SHA);
    assert!(command(&waiters.scripts, &[b"SCRIPT", b"LOAD", SOURCE]).starts_with(b"$40\r\n"));
    let upper = SHA.to_ascii_uppercase();
    let prepared = prepare(&waiters.scripts, b"EVALSHA", upper.as_bytes()).unwrap();
    assert_eq!(prepared.name, SHA);
    assert_eq!(
        command(&waiters.scripts, &[b"SCRIPT", b"FLUSH"]),
        b"+OK\r\n"
    );
    let mut from_prepared = Vec::new();
    with_args(&[b"EVALSHA", upper.as_bytes(), b"0"], |args| {
        assert!(
            prepared
                .run(
                    &waiters,
                    &db,
                    (args, 0),
                    None,
                    RespVersion::Resp2,
                    &mut from_prepared
                )
                .is_none()
        );
    });
    assert!(waiters.scripts.cache.lock().unwrap().source.is_empty());
    assert!(from_prepared.starts_with(b"-ERR "));
    let text = std::str::from_utf8(&from_prepared).unwrap();
    assert!(text.contains(&format!("script: {SHA},")));
    assert!(!text.contains(&format!("script: {upper},")));
    let mut from_eval = Vec::new();
    with_args(&[b"EVAL", SOURCE, b"0"], |args| {
        assert!(
            run(
                &db,
                DatabaseId(0),
                args,
                RespVersion::Resp2,
                &waiters,
                &mut from_eval
            )
            .unwrap()
        );
    });
    assert_eq!(from_prepared, from_eval);
    assert_cache_invariants(&waiters.scripts);
}
