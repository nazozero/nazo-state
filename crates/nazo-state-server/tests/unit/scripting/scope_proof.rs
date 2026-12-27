use super::{ReadProof, fixed_call};

#[test]
fn only_complete_provable_calls_use_fixed_rows() {
    for source in [
        b"return redis.call('GET',KEYS[1])".as_slice(),
        b" return redis . pcall ( \"SET\", ARGV [ 1 ], 'v' ); ",
        b"return redis.call('MGET', KEYS[2], KEYS[1])",
    ] {
        assert!(fixed_call(source, &[b"a", b"b"], &[b"a"]), "{source:?}");
    }
    for source in [
        b"return redis.call('TS.QUERYINDEX','x=y')".as_slice(),
        b"return redis.call('TS.MGET','FILTER','x=y')",
        b"return redis.call(ARGV[1],KEYS[1])",
        b"local call=redis.call; return call('GET',KEYS[1])",
        b"return redis.call('GET',KEYS[1]) or redis.call('TS.QUERYINDEX','x=y')",
        b"return redis.call('GET',KEYS[0])",
        b"return redis.call('GET',KEYS[3])",
        b"return redis.call('G\\069T',KEYS[1])",
        b"return redis.call('GET',KEYS[1]) -- comment",
        b"return redis.call('GET',KEYS[1]),redis.call('TS.QUERYINDEX','x=y')",
        b"returnredis.call('GET',KEYS[1])",
        b"return redis.call('GET',KEYS[1]) or bit.band(7,3)",
        b"return redis.call('GET',KEYS[1]) or table.concat({'a','b'})",
        b"return redis.call('GET',KEYS[1]) or ('abc'):match('a')",
    ] {
        assert!(!fixed_call(source, &[b"a", b"b"], &[b"a"]), "{source:?}");
    }
}

#[test]
fn only_bounded_native_reads_avoid_long_operation_epoch() {
    let keys = &[b"a".as_slice(), b"b".as_slice()];
    for source in [
        b"return redis.call('GET',KEYS[1])".as_slice(),
        b"return redis.pcall('MGET',KEYS[1],KEYS[2])",
        b"return redis.call('STRLEN',KEYS[1])",
    ] {
        assert!(
            ReadProof::parse(source).is_some_and(|proof| proof.permits(keys.len(), 0)),
            "{source:?}"
        );
    }
    for source in [
        b"return redis.call('SET',KEYS[1],'v')".as_slice(),
        b"return redis.call('GETDEL',KEYS[1])",
        b"return redis.call('HGETALL',KEYS[1])",
        b"return redis.call('TS.QUERYINDEX','x=y')",
        b"return redis.call('GET',KEYS[1]) or redis.call('GET',KEYS[2])",
        b"while true do end",
    ] {
        assert!(
            !ReadProof::parse(source).is_some_and(|proof| proof.permits(keys.len(), 0)),
            "{source:?}"
        );
    }
}

#[test]
fn source_proof_is_reused_only_for_sufficient_invocation_arguments() {
    let proof = ReadProof::parse(b"return redis.call('MGET',KEYS[2],ARGV[1])").unwrap();
    assert!(proof.permits(2, 1));
    assert!(!proof.permits(1, 1));
    assert!(!proof.permits(2, 0));
    assert!(ReadProof::parse(b"return redis.call('GET',KEYS[9])").is_none());
    assert!(ReadProof::parse(b"return redis.call('GET',KEYS[1],ARGV[1])").is_none());
}
