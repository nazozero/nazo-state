use super::fixed_call;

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
