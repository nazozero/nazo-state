//! Public scripting contract shared unchanged by both comparison roles.
use nazo_state_server::resp_codec::{Frame, Limits, RespVersion, decode};

const CALL: &[u8] = b"local r=redis.pcall(unpack(ARGV));return r.err";
const ACL: &[u8] = b"local ok,r=pcall(redis.acl_check_cmd,unpack(ARGV));if ok then return r and 'allowed' or 'denied' end;return tostring(r)";
const LIBRARY: &[u8] = b"#!lua name=metadata_contract\nredis.register_function{function_name='metadata_contract_call',flags={'no-writes'},callback=function(keys,args) local r=redis.pcall(unpack(args));return r.err end}";

fn bulk(bytes: &[u8], version: RespVersion, expected: &[u8]) {
    let (value, consumed) = decode(bytes, version, Limits::default()).unwrap().unwrap();
    assert_eq!(consumed, bytes.len());
    assert_eq!(value, Frame::Bulk(expected));
}

pub fn check(version: RespVersion, mut call: impl FnMut(&[&[u8]]) -> Vec<u8>) {
    let arity = b"ERR Wrong number of args calling Redis command from script".as_slice();
    let unknown = b"ERR Unknown Redis command called from script".as_slice();
    let forbidden = b"ERR This Redis command is not allowed from script".as_slice();
    let cases: &[(&[&[u8]], &[u8])] = &[
        (&[b"GeT"], arity),
        (&[b"GET", b"lua-meta:absent", b"extra"], arity),
        (&[b"SET", b"lua-meta:absent"], arity),
        (&[b"CoNfIg"], arity),
        (&[b"CoNfIg", b"GeT"], arity),
        (&[b"CONFIG", b"NoSuch"], unknown),
        (&[b"CONFIG", b"GET\0suffix", b"maxclients"], unknown),
        (&[b"CONFIG", b"\xff", b"maxclients"], unknown),
        (&[b"FUNCTION", b"STATS", b"extra"], arity),
        (&[b"SCRIPT", b"FLUSH"], forbidden),
        (&[b"NoSuchCommand"], unknown),
        (&[b"GET\0suffix", b"lua-meta:absent"], unknown),
        (&[b"\xff", b"lua-meta:absent"], unknown),
    ];
    bulk(
        &call(&[b"FUNCTION", b"LOAD", b"REPLACE", LIBRARY]),
        version,
        b"metadata_contract",
    );
    for verb in [b"EVAL".as_slice(), b"EVAL_RO", b"FCALL", b"FCALL_RO"] {
        for &(arguments, expected) in cases {
            let program = if verb.starts_with(b"FCALL") {
                b"metadata_contract_call".as_slice()
            } else {
                CALL
            };
            let mut command = vec![verb, program, b"0"];
            command.extend_from_slice(arguments);
            bulk(&call(&command), version, expected);
        }
    }
    let wrong_acl = b"ERR Wrong number of args for redis.acl_check_cmd()".as_slice();
    let invalid_acl = b"ERR Invalid command passed to redis.acl_check_cmd()".as_slice();
    let acl_cases: &[(&[&[u8]], &[u8])] = &[
        (&[b"gEt", b"lua-meta:absent"], b"allowed"),
        (&[b"GET"], wrong_acl),
        (&[b"GET", b"key", b"extra"], wrong_acl),
        (&[b"CONFIG"], wrong_acl),
        (&[b"CoNfIg", b"GeT"], wrong_acl),
        (&[b"CONFIG", b"GET", b"maxclients"], b"allowed"),
        // A fully qualified catalog name already resolves as a child. Keep
        // this existing metadata API behavior even though wire dispatch has
        // a different command-name grammar.
        (&[b"CoNfIg|GeT", b"unused", b"maxclients"], b"allowed"),
        (&[b"CONFIG", b"NoSuch"], invalid_acl),
        (&[b"CONFIG", b"GET\0suffix", b"key"], invalid_acl),
        (&[b"CONFIG", b"\xff", b"key"], invalid_acl),
        (&[b"GET\0suffix", b"key"], invalid_acl),
        (&[b"\xff", b"key"], invalid_acl),
    ];
    for &(arguments, expected) in acl_cases {
        let mut command = vec![b"EVAL".as_slice(), ACL, b"0"];
        command.extend_from_slice(arguments);
        bulk(&call(&command), version, expected);
    }
    let readonly = call(&[b"EVAL_RO", CALL, b"0", b"SET", b"lua-meta:readonly", b"bad"]);
    bulk(
        &readonly,
        version,
        b"ERR Write commands are not allowed from read-only scripts.",
    );
    assert_eq!(call(&[b"EXISTS", b"lua-meta:readonly"]), b":0\r\n");
    let response = call(&[
        b"EVAL",
        b"redis.call('SET','lua-meta:before-error','kept');redis.call('GET')",
        b"0",
    ]);
    assert!(response.starts_with(b"-ERR Wrong number of args calling Redis command from script"));
    bulk(&call(&[b"GET", b"lua-meta:before-error"]), version, b"kept");
    assert_eq!(call(&[b"PING"]), b"+PONG\r\n");
    let info = call(&[b"COMMAND", b"INFO", b"GET", b"CONFIG|GET"]);
    let (Frame::Array(rows), consumed) =
        decode(&info, version, Limits::default()).unwrap().unwrap()
    else {
        panic!("COMMAND INFO did not return an array");
    };
    assert_eq!(consumed, info.len());
    assert_eq!(rows.len(), 2);
    for (row, name, arity) in [
        (&rows[0], b"get".as_slice(), 2),
        (&rows[1], b"config|get".as_slice(), -3),
    ] {
        let Frame::Array(fields) = row else {
            panic!("missing command metadata")
        };
        assert_eq!(fields[0], Frame::Bulk(name));
        assert_eq!(fields[1], Frame::Integer(arity));
    }
}
