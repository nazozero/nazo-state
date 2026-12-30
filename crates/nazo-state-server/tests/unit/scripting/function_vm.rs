use super::{Invocation, LibraryVm, Lua, RespVersion, invalid};
use crate::scripting::{
    ScriptReplica,
    interrupt::{FunctionFrame, Registry},
    replies::FunctionReply,
};
use omnilua::Value;

impl LibraryVm {
    fn invoke(&self, name: &[u8], keys: &[&[u8]], args: &[&[u8]]) -> omnilua::Result<Value> {
        self.invoke_scoped(
            name,
            keys,
            args,
            |_, _, _| Err(invalid("Redis command requires an invocation host")),
            |_| Err(invalid("ACL check requires an invocation host")),
            |value, _| Ok(value),
        )
    }

    fn invoke_scoped<T>(
        &self,
        name: &[u8],
        keys: &[&[u8]],
        args: &[&[u8]],
        call: impl FnMut(&Lua, Vec<Vec<u8>>, RespVersion) -> omnilua::Result<Value>,
        acl: impl Fn(Vec<Vec<u8>>) -> omnilua::Result<bool>,
        finish: impl FnOnce(Value, RespVersion) -> omnilua::Result<T>,
    ) -> omnilua::Result<T> {
        let function = self
            .functions
            .get(name)
            .ok_or_else(|| invalid("Function not found"))?;
        self.invoke_controlled(None, function, [keys, args], call, acl, finish)
    }
}

impl Invocation<'_> {
    fn call(
        &self,
        name: Vec<u8>,
        keys: Vec<Vec<u8>>,
        args: Vec<Vec<u8>>,
        version: RespVersion,
        read_only: bool,
        mut host: impl FnMut(
            &[Vec<u8>],
            RespVersion,
            bool,
        ) -> std::io::Result<Result<Vec<u8>, &'static str>>,
    ) -> std::io::Result<Result<Vec<u8>, String>> {
        let registry = Registry::default();
        let count = keys.len();
        let verb = if read_only {
            b"FCALL_RO".to_vec()
        } else {
            b"FCALL".to_vec()
        };
        let mut argv = vec![verb, name, count.to_string().into_bytes()];
        argv.extend(keys);
        argv.extend(args);
        let invocation = registry
            .begin_function(FunctionFrame {
                argv,
                key_count: count,
                in_cluster: false,
                oom: false,
                replica: ScriptReplica::default(),
            })
            .unwrap();
        self.call_controlled(
            version,
            invocation.token().clone(),
            |args, inner, read_only| {
                host(args, inner, read_only).map(|result| result.map(FunctionReply::Encoded))
            },
        )
    }
}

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
fn function_invocations_reset_budgets_and_hooks_even_after_errors() {
    use crate::scripting::interrupt::Kind;

    let library = LibraryVm::load(
        br"#!lua name=budget
redis.register_function('probe', function(keys, args)
    if args[1] == 'stop' then
        local n=0
        for i=1,1000 do n=n+i end
        return n
    end
    local n = #string.rep('z', 140000)
    if args[1] == 'exceed' then return #string.rep('z', 140000) end
    if args[1] == 'error' then error('ordinary error') end
    return n
end)",
    )
    .unwrap();
    let registry = Registry::default();
    for mode in [
        b"ok".as_slice(),
        b"exceed",
        b"ok",
        b"error",
        b"ok",
        b"stop",
        b"ok",
    ] {
        let active = registry.begin(Kind::Function).unwrap();
        if mode == b"stop" {
            let mut out = Vec::new();
            registry.kill(Kind::Function, &mut out);
            assert_eq!(out, b"+OK\r\n");
        }
        let result = library.invoke_controlled(
            Some(active.token().clone()),
            &library.functions[b"probe".as_slice()],
            [&[], &[mode]],
            |_, _, _| unreachable!(),
            |_| unreachable!(),
            |value, _| Ok(value),
        );
        if mode == b"ok" {
            assert!(matches!(
                result.unwrap(),
                Value::Integer(140000) | Value::Number(140000.)
            ));
        } else {
            assert!(result.is_err(), "{mode:?}");
        }
        assert!(library.interrupt.borrow().is_none());
        assert!(matches!(
            library.hook_slot.raw_get::<_, Value>(1).unwrap(),
            Value::Nil
        ));
    }
}

#[test]
fn malformed_or_empty_registration_is_rejected() {
    assert!(LibraryVm::load(b"#!lua name=bad-name\nreturn 1").is_err());
    assert!(LibraryVm::load(b"#!lua name=empty\nreturn 1").is_err());
    assert!(LibraryVm::load(b"#!lua name=bad\nlocal c=redis.call\nredis.register_function('f', function() return c end)").is_err());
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
            .reserve()
            .unwrap()
            .call(
                b"counter".to_vec(),
                vec![],
                vec![],
                Resp2,
                false,
                |_, _, _| unreachable!(),
            )
            .unwrap()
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

#[test]
fn captured_redis_callback_uses_each_current_invocation() {
    use crate::resp_codec::RespVersion::{Resp2, Resp3};
    let source = br"#!lua name=bound
local run
local setresp
redis.register_function('f', function(keys, args)
    run = run or redis.call
    setresp = setresp or redis.setresp
    setresp(3)
    return run('GET', keys[1])
end)";
    let library = LibraryVm::load(source).unwrap();
    for key in [b"a", b"b"] {
        let value = library
            .invoke_scoped(
                b"f",
                &[key],
                &[],
                |lua, args, protocol| {
                    assert_eq!(protocol, Resp3);
                    assert_eq!(args, [b"GET".to_vec(), key.to_vec()]);
                    Ok(Value::String(lua.create_string(key)?))
                },
                |_| unreachable!(),
                |value, protocol| {
                    assert_eq!(protocol, Resp3);
                    Ok(value)
                },
            )
            .unwrap();
        let Value::String(value) = value else {
            panic!("expected string")
        };
        assert_eq!(value.as_bytes().unwrap(), key);
    }
    let result = library.invoke_scoped(
        b"f",
        &[b"a"],
        &[],
        |_, _, _| Err(super::invalid("ordinary host error")),
        |_| unreachable!(),
        |value, _| Ok(value),
    );
    assert!(result.is_err());
    let result = library.invoke_scoped(
        b"f",
        &[b"b"],
        &[],
        |_, _, _| Ok(Value::Boolean(false)),
        |_| unreachable!(),
        |_, protocol| Ok(protocol),
    );
    assert_eq!(result.unwrap(), Resp3);
    let next =
        LibraryVm::load(b"#!lua name=plain\nredis.register_function('g',function() return 7 end)")
            .unwrap();
    assert_eq!(
        next.invoke_scoped(
            b"g",
            &[],
            &[],
            |_, _, _| unreachable!(),
            |_| unreachable!(),
            |_, p| Ok(p)
        )
        .unwrap(),
        Resp2
    );
}

#[test]
fn worker_reuses_caller_transaction_and_aborts_on_host_failure() {
    use crate::{
        EmbeddedCommands,
        resp_codec::RespVersion::{Resp2, Resp3},
        session::Waiters,
    };
    use nazo_state::ByteStore;
    let worker = super::Worker::start().unwrap();
    let source = br"#!lua name=bridge
local call
redis.register_function('bump', function(keys, args)
    call=call or redis.call
    local n=call('INCR',keys[1])
    if args[1] == 'lua' then error('ordinary Lua error') end
    redis.setresp(3)
    return call('GET',keys[1])
end)";
    assert_eq!(worker.load(source.to_vec(), false).unwrap(), b"bridge");
    let db = ByteStore::new(4);
    let waiters = Waiters::default();
    let service = EmbeddedCommands::memory(&db);
    let mut peer = service.connect(Resp2);
    let staged = |mode: &[u8]| {
        let invocation = worker.reserve().unwrap();
        crate::transaction::script_rows(&db, 0, &waiters, &[b"n"], false, |rows, _query| {
            invocation
                .call(
                    b"bump".to_vec(),
                    vec![b"n".to_vec()],
                    vec![mode.to_vec()],
                    Resp2,
                    false,
                    |args, version, read_only| {
                        if args[0] == b"GET" {
                            assert_eq!(version, Resp3);
                            if mode == b"io" {
                                return Err(std::io::Error::other("injected store failure"));
                            }
                        }
                        crate::scripting::host::tests::execute_nested(
                            &rows,
                            &[b"n"],
                            read_only,
                            args,
                            version,
                        )
                    },
                )
                .map(|result| result.unwrap_or_else(String::into_bytes))
        })
    };
    assert_eq!(staged(b"ok").unwrap(), b"$1\r\n1\r\n");
    assert!(staged(b"io").is_err());
    assert_eq!(peer.command(&[b"GET", b"n"]).unwrap(), b"$1\r\n1\r\n");
    assert!(
        String::from_utf8(staged(b"lua").unwrap())
            .unwrap()
            .contains("ordinary Lua error")
    );
    assert_eq!(peer.command(&[b"GET", b"n"]).unwrap(), b"$1\r\n2\r\n");
    assert_eq!(staged(b"ok").unwrap(), b"$1\r\n3\r\n");
}

#[test]
fn function_commands_share_live_closures_and_reload_source_from_snapshot() {
    use crate::{
        EmbeddedCommands, database::DatabaseLimit, engine::Engine, resp_codec::RespVersion,
    };
    use nazo_state::ByteStore;

    let source = br"#!lua name=repeatable
local n=0
local call
redis.register_function('nextval',function(keys,args)
  call=call or redis.call
  n=n+1
  call('SET',keys[1],args[1])
  return n
end)";
    let store = ByteStore::new(4);
    let service = EmbeddedCommands::memory(&store);
    let mut a = service.connect(RespVersion::Resp2);
    let mut b = service.connect(RespVersion::Resp3);
    assert_eq!(
        a.command(&[b"FUNCTION", b"LOAD", source]).unwrap(),
        b"$10\r\nrepeatable\r\n"
    );
    assert_eq!(
        a.command(&[b"FCALL", b"nextval", b"1", b"k", b"first"])
            .unwrap(),
        b":1\r\n"
    );
    assert_eq!(
        b.command(&[b"FCALL", b"nextval", b"1", b"k", b"second"])
            .unwrap(),
        b":2\r\n"
    );
    assert!(
        a.command(&[
            b"FUNCTION",
            b"LOAD",
            b"REPLACE",
            b"#!lua name=repeatable\nreturn 0"
        ])
        .unwrap()
        .starts_with(b"-ERR")
    );
    assert_eq!(
        a.command(&[b"FCALL", b"nextval", b"1", b"k", b"third"])
            .unwrap(),
        b":3\r\n"
    );

    let snapshot = store
        .command_scope(|read| Ok((Vec::new(), crate::rdb::snapshot(read)?)))
        .unwrap();
    let restored = ByteStore::new(4);
    crate::rdb::install(&restored, &snapshot, DatabaseLimit::Sparse, || {}).unwrap();
    let recovered = EmbeddedCommands::memory(&restored);
    let mut c = recovered.connect(RespVersion::Resp2);
    assert_eq!(c.command(&[b"GET", b"k"]).unwrap(), b"$5\r\nthird\r\n");
    assert_eq!(
        c.command(&[b"FCALL", b"nextval", b"1", b"k", b"fourth"])
            .unwrap(),
        b":1\r\n"
    );
    assert_eq!(c.command(&[b"GET", b"k"]).unwrap(), b"$6\r\nfourth\r\n");
}

#[test]
fn failed_catalog_commit_preserves_old_live_functions() {
    use crate::resp_codec::RespVersion::Resp2;
    let worker = super::Worker::start().unwrap();
    let source = br"#!lua name=stay
local count=0
redis.register_function('f',function() count=count+1; return count end)";
    worker.load(source.to_vec(), false).unwrap();
    let go = || {
        worker
            .reserve()
            .unwrap()
            .call(
                b"f".to_vec(),
                vec![],
                vec![],
                Resp2,
                false,
                |_, _, _| unreachable!(),
            )
            .unwrap()
            .unwrap()
    };
    assert_eq!(go(), b":1\r\n");
    assert!(
        worker
            .mutate(
                super::Mutation::Load {
                    source: source.to_vec(),
                    replace: true
                },
                |_| Err(std::io::Error::other("injected catalog commit failure"))
            )
            .is_err()
    );
    assert_eq!(go(), b":2\r\n");
}

#[test]
fn batch_restore_and_deletion_preserve_unaffected_closures() {
    use crate::{EmbeddedCommands, rdb::function_payload as codec, resp_codec::RespVersion};
    use nazo_state::ByteStore;

    let keep = br"#!lua name=Keep
local n=0
redis.register_function('Increment', function() n=n+1; return n end)";
    let replace = br"#!lua name=Old
redis.register_function('old', function() return 10 end)";
    let new = br"#!lua name=Old
redis.register_function('new', function() return 20 end)";
    let collision = br"#!lua name=Collision
redis.register_function('iNCREMENT', function() return 99 end)";
    let dump =
        |sources: &[&[u8]]| codec::encode(sources, codec::MAX_LIBRARIES, codec::MAX_BYTES).unwrap();

    let store = ByteStore::new(4);
    let app = EmbeddedCommands::memory(&store);
    let mut conn = app.connect(RespVersion::Resp2);
    assert_eq!(
        conn.command(&[b"FUNCTION", b"LOAD", keep]).unwrap(),
        b"$4\r\nKeep\r\n"
    );
    assert_eq!(
        conn.command(&[b"FUNCTION", b"LOAD", replace]).unwrap(),
        b"$3\r\nOld\r\n"
    );
    assert_eq!(
        conn.command(&[b"FCALL", b"INCREMENT", b"0"]).unwrap(),
        b":1\r\n"
    );
    let rejected = dump(&[new, collision]);
    assert!(
        conn.command(&[b"FUNCTION", b"RESTORE", &rejected, b"REPLACE"])
            .unwrap()
            .starts_with(b"-ERR")
    );
    assert_eq!(conn.command(&[b"FCALL", b"old", b"0"]).unwrap(), b":10\r\n");
    assert_eq!(
        conn.command(&[b"FCALL", b"increment", b"0"]).unwrap(),
        b":2\r\n"
    );
    let accepted = dump(&[new]);
    assert_eq!(
        conn.command(&[b"FUNCTION", b"RESTORE", &accepted, b"REPLACE"])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(conn.command(&[b"FCALL", b"new", b"0"]).unwrap(), b":20\r\n");
    assert_eq!(
        conn.command(&[b"FCALL", b"inCreMent", b"0"]).unwrap(),
        b":3\r\n"
    );
    assert!(
        conn.command(&[b"FUNCTION", b"DELETE", b"old"])
            .unwrap()
            .starts_with(b"-ERR")
    );
    assert_eq!(
        conn.command(&[b"FUNCTION", b"DELETE", b"Old"]).unwrap(),
        b"+OK\r\n"
    );
    assert!(
        conn.command(&[b"FCALL", b"new", b"0"])
            .unwrap()
            .starts_with(b"-ERR")
    );
    assert_eq!(
        conn.command(&[b"FCALL", b"Increment", b"0"]).unwrap(),
        b":4\r\n"
    );
    assert_eq!(
        conn.command(&[b"FUNCTION", b"FLUSH", b"ASYNC"]).unwrap(),
        b"+OK\r\n"
    );
    assert!(
        conn.command(&[b"FCALL", b"increment", b"0"])
            .unwrap()
            .starts_with(b"-ERR")
    );
    assert_eq!(
        conn.command(&[b"FUNCTION", b"RESTORE", &dump(&[keep])])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        conn.command(&[b"FCALL", b"increment", b"0"]).unwrap(),
        b":1\r\n"
    );
}

#[test]
fn read_only_function_flag_is_enforced_by_both_call_forms() {
    use crate::{EmbeddedCommands, resp_codec::RespVersion};
    use nazo_state::ByteStore;

    let code = br"#!lua name=modes
local n = 0
redis.register_function('counter', function() n = n + 1; return n end)
redis.register_function{
    function_name = 'reader', description = 'lookup', flags = {'NO-WRITES'},
    callback = function(keys) return redis.call('GET', keys[1]) end
}
redis.register_function{
    function_name = 'writer', flags = {'no-writes'},
    callback = function(keys) return redis.call('SET', keys[1], 'changed') end
}";
    let db = ByteStore::new(4);
    let app = EmbeddedCommands::memory(&db);
    let mut peer = app.connect(RespVersion::Resp2);
    assert_eq!(
        peer.command(&[b"FUNCTION", b"LOAD", code]).unwrap(),
        b"$5\r\nmodes\r\n"
    );
    assert_eq!(
        peer.command(&[b"SET", b"k", b"original"]).unwrap(),
        b"+OK\r\n"
    );
    for verb in [b"FCALL".as_slice(), b"FCALL_RO"] {
        assert_eq!(
            peer.command(&[verb, b"reader", b"1", b"k"]).unwrap(),
            b"$8\r\noriginal\r\n"
        );
        assert!(
            peer.command(&[verb, b"writer", b"1", b"k"])
                .unwrap()
                .starts_with(b"-ERR ")
        );
        assert_eq!(
            peer.command(&[b"GET", b"k"]).unwrap(),
            b"$8\r\noriginal\r\n"
        );
    }
    assert!(
        peer.command(&[b"FCALL_RO", b"counter", b"0"])
            .unwrap()
            .starts_with(b"-ERR ")
    );
    assert_eq!(
        peer.command(&[b"FCALL", b"counter", b"0"]).unwrap(),
        b":1\r\n"
    );
}

#[test]
fn function_counts_do_not_mistake_reserved_owner_for_idle() {
    use super::Worker;

    let worker = Worker::start().unwrap();
    assert_eq!(worker.reserve().unwrap().counts().unwrap(), (0, 0));
    worker
        .load(
            b"#!lua name=counts\nredis.register_function('a',function() end)\nredis.register_function('b',function() end)".to_vec(),
            false,
        )
        .unwrap();
    {
        let invocation = worker.reserve().unwrap();
        assert!(worker.reserve().is_err());
        assert_eq!(invocation.counts().unwrap(), (1, 2));
    }
    assert_eq!(worker.reserve().unwrap().counts().unwrap(), (1, 2));
}

#[test]
fn function_variadic_exists_checks_every_key_against_declarations() {
    use crate::{EmbeddedCommands, resp_codec::RespVersion};
    use nazo_state::ByteStore;

    let code = br"#!lua name=reads
redis.register_function{
    function_name = 'probe', flags = {'no-writes'},
    callback = function(keys,args) return redis.call('EXISTS',keys[1],args[1],keys[1]) end
}";
    let store = ByteStore::new(4);
    let app = EmbeddedCommands::memory(&store);
    let mut peer = app.connect(RespVersion::Resp2);
    assert_eq!(
        peer.command(&[b"FUNCTION", b"LOAD", code]).unwrap(),
        b"$5\r\nreads\r\n"
    );
    assert_eq!(peer.command(&[b"SET", b"k", b"value"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        peer.command(&[b"FCALL_RO", b"probe", b"2", b"k", b"missing", b"missing"])
            .unwrap(),
        b":2\r\n"
    );
    let denied = peer
        .command(&[b"FCALL_RO", b"probe", b"1", b"k", b"outside"])
        .unwrap();
    assert!(
        denied.starts_with(b"-ERR ")
            && denied
                .windows(b"undeclared key".len())
                .any(|s| s == b"undeclared key"),
        "{denied:?}"
    );
}

#[test]
fn function_conditional_set_reuses_staged_old_value_and_expiry() {
    use crate::{EmbeddedCommands, resp_codec::RespVersion};
    use nazo_state::ByteStore;

    let code = br"#!lua name=updates
redis.register_function('advance', function(keys)
    redis.call('SET',keys[1],'old','NX','PXAT',4102444800123)
    return {redis.call('SET',keys[1],'new','XX','KEEPTTL','GET'),
            redis.call('SET',keys[1],'overwrite','NX'),
            redis.call('GET',keys[1]),
            redis.call('PEXPIRETIME',keys[1])}
end)";
    let store = ByteStore::new(4);
    let app = EmbeddedCommands::memory(&store);
    let mut peer = app.connect(RespVersion::Resp2);
    assert_eq!(
        peer.command(&[b"FUNCTION", b"LOAD", code]).unwrap(),
        b"$7\r\nupdates\r\n"
    );
    assert_eq!(
        peer.command(&[b"FCALL", b"advance", b"1", b"k"]).unwrap(),
        b"*4\r\n$3\r\nold\r\n$-1\r\n$3\r\nnew\r\n:4102444800123\r\n"
    );
    assert_eq!(peer.command(&[b"GET", b"k"]).unwrap(), b"$3\r\nnew\r\n");
    assert_eq!(
        peer.command(&[b"PEXPIRETIME", b"k"]).unwrap(),
        b":4102444800123\r\n"
    );
}

#[test]
fn variadic_script_delete_validates_all_keys_before_staging() {
    use crate::{EmbeddedCommands, resp_codec::RespVersion};
    use nazo_state::ByteStore;

    let store = ByteStore::new(4);
    let app = EmbeddedCommands::memory(&store);
    let mut admin = app.connect(RespVersion::Resp2);
    let mut actor = app.connect(RespVersion::Resp2);
    let first = b"owned:first".as_slice();
    let second = b"other:second".as_slice();
    let script = b"local e=redis.pcall('DEL',KEYS[1],ARGV[1]); return e.err";
    for key in [first, second] {
        assert_eq!(admin.command(&[b"SET", key, b"kept"]).unwrap(), b"+OK\r\n");
    }
    let undeclared = admin
        .command(&[b"EVAL", script, b"1", first, second])
        .unwrap();
    assert_eq!(undeclared, b"$33\r\nscript accessed an undeclared key\r\n");
    assert_eq!(
        admin
            .command(&[
                b"ACL",
                b"SETUSER",
                b"script-runner",
                b"on",
                b">pw",
                b"+eval",
                b"+fcall",
                b"~*",
                b"(+del ~owned:*)",
            ])
            .unwrap(),
        b"+OK\r\n",
    );
    assert_eq!(
        actor.command(&[b"AUTH", b"script-runner", b"pw"]).unwrap(),
        b"+OK\r\n",
    );
    assert_eq!(
        actor
            .command(&[b"EVAL", script, b"2", first, second, second])
            .unwrap(),
        b"$25\r\nACL denied script command\r\n",
    );

    let library = br"#!lua name=deletions
redis.register_function('remove_pair',function(keys)
    local reply=redis.pcall('DEL',keys[1],keys[2],keys[1])
    if type(reply)=='table' then return reply.err end
    return reply
end)";
    assert_eq!(
        admin.command(&[b"FUNCTION", b"LOAD", library]).unwrap(),
        b"$9\r\ndeletions\r\n",
    );
    assert_eq!(
        actor
            .command(&[b"FCALL", b"remove_pair", b"2", first, second])
            .unwrap(),
        b"$25\r\nACL denied script command\r\n",
    );
    for key in [first, second] {
        assert_eq!(admin.command(&[b"GET", key]).unwrap(), b"$4\r\nkept\r\n");
    }
    assert_eq!(
        actor
            .command(&[b"FCALL", b"remove_pair", b"2", first, b"owned:absent"])
            .unwrap(),
        b":1\r\n",
    );
    assert_eq!(admin.command(&[b"GET", first]).unwrap(), b"$-1\r\n");
    assert_eq!(admin.command(&[b"GET", second]).unwrap(), b"$4\r\nkept\r\n");
}

#[test]
fn lua_mget_accounts_for_duplicate_payloads_and_framing_before_serialization() {
    use crate::{EmbeddedCommands, resp_codec::RespVersion};
    use nazo_state::ByteStore;

    let store = ByteStore::new(4);
    let app = EmbeddedCommands::memory(&store);
    let mut client = app.connect(RespVersion::Resp2);
    let script = b"
        local reply=redis.pcall('MGET',KEYS[1],KEYS[1])
        return reply.err or (#reply[1] + #reply[2])
    ";
    // Duplicating an ordinary value can cross the former 1 MiB frame cap.
    let value = vec![b'x'; 524_289];
    assert_eq!(
        client.command(&[b"SET", b"big", &value]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        client.command(&[b"EVAL_RO", script, b"1", b"big"]).unwrap(),
        b":1048578\r\n"
    );
    let large = vec![b'x'; crate::resp::MAX_FRAME / 2];
    assert_eq!(
        client.command(&[b"SET", b"big", &large]).unwrap(),
        b"+OK\r\n"
    );
    let error = client.command(&[b"EVAL_RO", script, b"1", b"big"]).unwrap();
    assert!(String::from_utf8_lossy(&error).contains("script reply exceeds limits"));
    let error = client
        .command(&[
            b"EVAL_RO",
            b"return redis.pcall('MGET',KEYS[1],ARGV[1]).err",
            b"1",
            b"big",
            b"outside",
        ])
        .unwrap();
    assert_eq!(error, b"$33\r\nscript accessed an undeclared key\r\n");
}

#[test]
fn lua_hash_read_and_delete_keep_declared_key_and_nested_acl_checks() {
    use crate::{EmbeddedCommands, resp_codec::RespVersion};
    use nazo_state::ByteStore;

    let store = ByteStore::new(4);
    let app = EmbeddedCommands::memory(&store);
    let mut admin = app.connect(RespVersion::Resp2);
    let mut actor = app.connect(RespVersion::Resp2);
    let key = b"lua:hash";
    let field = b"not-a-declared-key";
    assert_eq!(
        admin.command(&[b"HSET", key, field, b"kept"]).unwrap(),
        b":1\r\n"
    );
    let undeclared = b"return redis.pcall('HGET',ARGV[1],ARGV[2]).err";
    assert_eq!(
        admin
            .command(&[b"EVAL_RO", undeclared, b"0", key, field])
            .unwrap(),
        b"$33\r\nscript accessed an undeclared key\r\n"
    );
    assert_eq!(
        admin
            .command(&[
                b"ACL",
                b"SETUSER",
                b"hash-reader",
                b"on",
                b">pw",
                b"+eval",
                b"+eval_ro",
                b"+hget",
                b"~*",
            ])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        actor.command(&[b"AUTH", b"hash-reader", b"pw"]).unwrap(),
        b"+OK\r\n"
    );
    let read = b"return redis.call('HGET',KEYS[1],ARGV[1])";
    assert_eq!(
        actor
            .command(&[b"EVAL_RO", read, b"1", key, field])
            .unwrap(),
        b"$4\r\nkept\r\n"
    );
    let remove = b"return redis.pcall('HDEL',KEYS[1],ARGV[1]).err";
    assert_eq!(
        actor.command(&[b"EVAL", remove, b"1", key, field]).unwrap(),
        b"$25\r\nACL denied script command\r\n"
    );
    assert_eq!(
        admin.command(&[b"HGET", key, field]).unwrap(),
        b"$4\r\nkept\r\n"
    );
}

#[test]
fn aborted_catalog_exec_restores_original_closures_after_multiple_edits() {
    use super::{Mutation, RestorePolicy};
    use crate::resp_codec::RespVersion::Resp2;

    let worker = super::Worker::start().unwrap();
    let source = br"#!lua name=keep
local n=0
redis.register_function('counter',function() n=n+1;return n end)";
    let other = br"#!lua name=other
redis.register_function('other',function() return 20 end)";
    worker.load(source.to_vec(), false).unwrap();
    let owner = worker.reserve().unwrap();
    let call = |name: &[u8]| {
        owner
            .call(
                name.to_vec(),
                vec![],
                vec![],
                Resp2,
                false,
                |_, _, _| unreachable!(),
            )
            .unwrap()
    };
    assert_eq!(call(b"counter").unwrap(), b":1\r\n");
    {
        let mut staged = owner.catalog_exec().unwrap();
        staged
            .stage(Mutation::Flush { asynchronous: true })
            .unwrap()
            .unwrap();
        assert!(call(b"counter").is_err());
        staged
            .stage(Mutation::Restore {
                sources: vec![other.to_vec()],
                policy: RestorePolicy::Flush,
            })
            .unwrap()
            .unwrap();
        assert_eq!(call(b"other").unwrap(), b":20\r\n");
        staged
            .stage(Mutation::Load {
                source: source.to_vec(),
                replace: false,
            })
            .unwrap()
            .unwrap();
        assert_eq!(call(b"counter").unwrap(), b":1\r\n");
    }
    assert_eq!(call(b"counter").unwrap(), b":2\r\n");
    assert!(call(b"other").is_err());
    assert_eq!(owner.counts().unwrap(), (1, 1));
}

#[test]
fn captured_bridge_forwards_all_variadic_arguments_across_invocations() {
    use crate::resp_codec::RespVersion::Resp3;
    let source = br"#!lua name=varargs
local call, protected
redis.register_function('f',function(keys,args)
    call=call or redis.call
    protected=protected or redis.pcall
    redis.setresp(3)
    local n=tonumber(args[1])
    local t={}
    for i=1,n do t[i]=keys[1] end
    local answer=call('EXISTS',table.unpack(t))
    local e=protected('GET',keys[1])
    if not e.err then error('expected host error') end
    return answer
end)";
    let lib = LibraryVm::load(source).unwrap();
    for (key, count) in [
        (b"a".as_slice(), 48usize),
        (b"b", 80),
        (b"c", 120),
        (b"z", 1),
    ] {
        let count_arg = count.to_string();
        let mut calls = 0;
        let actual = lib
            .invoke_scoped(
                b"f",
                &[key],
                &[count_arg.as_bytes()],
                |_, args, protocol| {
                    calls += 1;
                    assert_eq!(protocol, Resp3);
                    if calls == 1 {
                        assert_eq!(args.len(), count + 1);
                        assert_eq!(args[0], b"EXISTS");
                        assert!(args[1..].iter().all(|arg| arg == key));
                        Ok(Value::Integer(count as i64))
                    } else {
                        assert_eq!(args, [b"GET".to_vec(), key.to_vec()]);
                        Err(super::invalid("host error"))
                    }
                },
                |_| unreachable!(),
                |value, version| {
                    assert_eq!(version, Resp3);
                    Ok(value)
                },
            )
            .unwrap();
        assert_eq!(calls, 2);
        assert!(
            matches!(actual, Value::Integer(n) if n == count as i64)
                || matches!(actual, Value::Number(n) if n == count as f64)
        );
    }
}

#[test]
fn host_bridge_is_not_dumpable_while_user_functions_remain_dumpable() {
    let lib = LibraryVm::load(
        br"#!lua name=nodump
redis.register_function('f',function()
    local call=redis.call
    local a=pcall(string.dump,call)
    local b=pcall(string.dump,redis.pcall)
    local c=pcall(string.dump,function() return 7 end)
    return (not a) and (not b) and c
end)",
    )
    .unwrap();
    assert!(matches!(
        lib.invoke(b"f", &[], &[]).unwrap(),
        Value::Boolean(true)
    ));
}

#[test]
fn cold_catalog_replacement_does_not_compile_incompatible_previous_source() {
    use crate::{
        EmbeddedCommands, engine::Engine, rdb::function_payload as codec, resp_codec::RespVersion,
    };
    use nazo_state::{ByteStore, TransactionEdit};

    let portable =
        b"#!lua name=portable\nredis.register_function('portable_f',function() return 17 end)";
    let legacy = b"#!lua name=legacy\nredis.register_function('legacy_f',function() local goto=41; return goto end)";
    let encode =
        |sources: &[&[u8]]| codec::encode(sources, codec::MAX_LIBRARIES, codec::MAX_BYTES).unwrap();
    let invalid = encode(&[portable, legacy]);
    let good = encode(&[portable]);
    for flush in [false, true] {
        let store = ByteStore::new(4);
        store.insert(b"ordinary", b"safe");
        Engine::commit_lookup(&store, &[codec::KEY], |_, _| {
            Ok((
                vec![TransactionEdit::Put {
                    value: invalid.clone(),
                    no_evict: true,
                    expires_at: None,
                    access: Default::default(),
                }],
                (),
            ))
        })
        .unwrap();
        let service = EmbeddedCommands::memory(&store);
        let mut conn = service.connect(RespVersion::Resp2);
        assert_eq!(
            conn.command(&[b"GET", b"ordinary"]).unwrap(),
            b"$4\r\nsafe\r\n"
        );
        assert!(
            conn.command(&[b"FCALL", b"portable_f", b"0"])
                .unwrap()
                .starts_with(b"-ERR stored Lua function catalog")
        );
        assert_eq!(store.get_owned(codec::KEY).unwrap(), invalid);
        assert!(
            conn.command(&[b"FUNCTION", b"RESTORE", &invalid, b"FLUSH"])
                .unwrap()
                .starts_with(b"-ERR")
        );
        assert_eq!(store.get_owned(codec::KEY).unwrap(), invalid);
        if flush {
            assert_eq!(
                conn.command(&[b"FUNCTION", b"FLUSH", b"SYNC"]).unwrap(),
                b"+OK\r\n"
            );
            assert_eq!(store.get_owned(codec::KEY).unwrap(), encode(&[]));
        } else {
            assert_eq!(
                conn.command(&[b"FUNCTION", b"RESTORE", &good, b"FLUSH"])
                    .unwrap(),
                b"+OK\r\n"
            );
            assert_eq!(
                conn.command(&[b"FCALL", b"portable_f", b"0"]).unwrap(),
                b":17\r\n"
            );
            assert_eq!(store.get_owned(codec::KEY).unwrap(), good);
        }
        assert_eq!(
            conn.command(&[b"GET", b"ordinary"]).unwrap(),
            b"$4\r\nsafe\r\n"
        );
    }
}
