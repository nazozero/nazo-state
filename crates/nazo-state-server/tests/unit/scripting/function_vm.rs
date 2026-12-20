use super::LibraryVm;
use omnilua::Value;

#[test]
fn function_uses_one_live_library_closure() {
    let source = br"#!lua name=counter
local n=0
redis.register_function('increment', function(keys, args)
    n=n+1
    return n + tonumber(args[1])
end)";
    let library = LibraryVm::load(source).unwrap();
    assert_eq!(library.name(), b"counter");
    for expected in [11.0, 12.0] {
        let actual = library.invoke(b"increment", &[], &[b"10"]).unwrap();
        assert!(
            matches!(actual, Value::Number(n) if n == expected)
                || matches!(actual, Value::Integer(n) if n as f64 == expected)
        );
    }
    let reloaded = LibraryVm::load(source).unwrap();
    assert!(matches!(
        reloaded.invoke(b"increment", &[], &[b"10"]).unwrap(),
        Value::Number(11.0) | Value::Integer(11)
    ));
}

#[test]
fn malformed_or_empty_registration_is_rejected() {
    assert!(LibraryVm::load(b"#!lua name=bad-name\nreturn 1").is_err());
    assert!(LibraryVm::load(b"#!lua name=empty\nreturn 1").is_err());
    let repeated = br"#!lua name=duplicate
redis.register_function('f',function() return 1 end)
redis.register_function('f',function() return 2 end)";
    assert!(LibraryVm::load(repeated).is_err());
}

#[test]
fn worker_keeps_state_and_failed_replace_preserves_callable() {
    use crate::resp_codec::RespVersion::Resp2;
    let worker = super::Worker::start().unwrap();
    let source = br"#!lua name=live
local n=0
redis.register_function('counter',function() n=n+1; return n end)";
    assert_eq!(worker.load(source.to_vec(), false).unwrap(), b"live");
    let call = || {
        worker
            .call(b"counter".to_vec(), vec![], vec![], Resp2)
            .unwrap()
    };
    assert_eq!(call(), b":1\r\n");
    assert!(
        worker
            .load(b"#!lua name=live\nreturn 0".to_vec(), true)
            .is_err()
    );
    let collision = br"#!lua name=other
redis.register_function('counter',function() return 9 end)";
    assert!(worker.load(collision.to_vec(), false).is_err());
    assert_eq!(call(), b":2\r\n");
    assert_eq!(worker.load(source.to_vec(), true).unwrap(), b"live");
    assert_eq!(call(), b":1\r\n");
}
