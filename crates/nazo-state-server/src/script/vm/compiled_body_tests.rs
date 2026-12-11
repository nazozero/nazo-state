//! Shared behavioral checks for source compilation and optional pure-byte reuse.
use super::*;
use crate::{script, session::Waiters};

fn arguments<R>(parts: &[&[u8]], run: impl FnOnce(Args<'_>) -> R) -> R {
    let mut bytes = Vec::new();
    let mut spans = Vec::new();
    for part in parts {
        let start = bytes.len();
        bytes.extend_from_slice(part);
        spans.push((start, bytes.len()));
    }
    run(Args::from_spans(&bytes, &spans))
}

fn command(store: &nazo_state::ByteStore, waiters: &Waiters, parts: &[&[u8]]) -> Vec<u8> {
    arguments(parts, |args| {
        let mut out = Vec::new();
        assert!(
            script::run(
                store,
                nazo_state::DatabaseId(0),
                args,
                RespVersion::Resp2,
                waiters,
                &mut out,
            )
            .unwrap()
        );
        out
    })
}

#[test]
fn repeated_user_bodies_keep_bindings_error_lines_and_single_execution() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = nazo_state::ByteStore::new(4);
        let runtime = crate::EmbeddedCommands::memory(&store);
        let mut connection = runtime.connect(version);
        let source = b"local n=0; local function step() n=n+1; return n end; redis.call('SET',KEYS[1],ARGV[1]); return {step(),step(),ARGV[1],redis.call('GET',KEYS[1]),redis.call('INCR','compiled-effects'),'\\000\\255'}";
        let digest = script::digest(source);
        let upper_digest = digest.to_ascii_uppercase();
        for round in 0..6 {
            let value = [round as u8, 0, 255, b'\n'];
            let key = if round % 2 == 0 { b"one" } else { b"two" };
            let parts: &[&[u8]] = if round % 2 == 0 {
                &[b"EVAL", source, b"1", key, &value]
            } else {
                &[b"EVALSHA", upper_digest.as_bytes(), b"1", key, &value]
            };
            let mut expected = b"*6\r\n:1\r\n:2\r\n".to_vec();
            resp::bulk(&mut expected, Some(&value));
            resp::bulk(&mut expected, Some(&value));
            resp::int(&mut expected, round + 1);
            resp::bulk(&mut expected, Some(&[0, 255]));
            assert_eq!(connection.command(parts).unwrap(), expected);
        }
        let denied = connection
            .command(&[b"EVAL_RO", source, b"1", b"readonly-key", b"unused"])
            .unwrap();
        assert!(denied.starts_with(b"-ERR "), "{denied:?}");
        assert_eq!(
            connection.command(&[b"GET", b"compiled-effects"]).unwrap(),
            b"$1\r\n6\r\n"
        );
        let absent = if version == RespVersion::Resp2 {
            b"$-1\r\n".as_slice()
        } else {
            b"_\r\n".as_slice()
        };
        assert_eq!(
            connection.command(&[b"GET", b"readonly-key"]).unwrap(),
            absent
        );
        let failing = b"local name=ARGV[1]\nredis.call('INCR',KEYS[1])\nerror('compiled-stop')";
        let failure_hash = script::digest(failing);
        let mut cold_error = None;
        for round in 0..6 {
            let parts: &[&[u8]] = if round % 2 == 0 {
                &[b"EVAL", failing, b"1", b"failed-effects", b"name"]
            } else {
                &[
                    b"EVALSHA",
                    failure_hash.as_bytes(),
                    b"1",
                    b"failed-effects",
                    b"name",
                ]
            };
            let reply = connection.command(parts).unwrap();
            let text = String::from_utf8_lossy(&reply);
            assert!(text.starts_with("-ERR ") && text.contains("compiled-stop"));
            assert!(text.contains(&format!("script: {failure_hash}, on @user_script:")));
            if let Some(expected) = &cold_error {
                assert_eq!(&reply, expected, "runtime error changed after cache reuse");
            } else {
                cold_error = Some(reply);
            }
            assert_eq!(
                connection.command(&[b"GET", b"failed-effects"]).unwrap(),
                format!("$1\r\n{}\r\n", round + 1).as_bytes()
            );
        }
        for invalid in [b"return )".as_slice(), b"\x1bLua".as_slice()] {
            let hash = script::digest(invalid);
            for parts in [
                &[b"EVAL".as_slice(), invalid, b"0"][..],
                &[b"SCRIPT".as_slice(), b"LOAD", invalid][..],
                &[b"EVAL".as_slice(), invalid, b"0"][..],
            ] {
                let reply = connection.command(parts).unwrap();
                assert!(reply.starts_with(b"-ERR Error compiling script (new function): "));
                assert_eq!(
                    connection
                        .command(&[b"SCRIPT", b"EXISTS", hash.as_bytes()])
                        .unwrap(),
                    b"*1\r\n:0\r\n"
                );
            }
        }
        let function = b"#!lua name=compile_control\nlocal n=0; redis.register_function('compile_tick', function() n=n+1; return n end)";
        assert_eq!(
            connection
                .command(&[b"FUNCTION", b"LOAD", function])
                .unwrap(),
            b"$15\r\ncompile_control\r\n"
        );
        assert_eq!(
            connection
                .command(&[b"FCALL", b"compile_tick", b"0"])
                .unwrap(),
            b":1\r\n"
        );
        assert_eq!(
            connection.command(&[b"SCRIPT", b"FLUSH", b"SYNC"]).unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(
            connection
                .command(&[b"EVALSHA", digest.as_bytes(), b"0"])
                .unwrap(),
            b"-NOSCRIPT No matching script. Please use EVAL.\r\n"
        );
        assert_eq!(
            connection
                .command(&[b"FCALL", b"compile_tick", b"0"])
                .unwrap(),
            b":2\r\n"
        );
    }
}

#[test]
fn digest_slot_alias_never_replaces_the_supplied_eval_source() {
    let store = nazo_state::ByteStore::new(4);
    let waiters = Waiters::default();
    let supplied = b"return 'supplied'";
    let retained = b"return 'retained'";
    let hash = script::digest(supplied);
    // Exercise a colliding digest slot without relying on generating a real
    // SHA-1 collision. The existing source-cache admission is the only seam.
    waiters.scripts.remember(&hash, retained, true);
    for _ in 0..5 {
        assert_eq!(
            command(&store, &waiters, &[b"EVALSHA", hash.as_bytes(), b"0"]),
            b"$8\r\nretained\r\n"
        );
        assert_eq!(
            command(&store, &waiters, &[b"EVAL", supplied, b"0"]),
            b"$8\r\nsupplied\r\n"
        );
    }
    assert_eq!(
        command(&store, &waiters, &[b"SCRIPT", b"LOAD", supplied]),
        format!("$40\r\n{hash}\r\n").as_bytes()
    );
    assert_eq!(
        command(&store, &waiters, &[b"EVALSHA", hash.as_bytes(), b"0"]),
        b"$8\r\nretained\r\n"
    );
    assert_eq!(
        command(&store, &waiters, &[b"SCRIPT", b"FLUSH"]),
        b"+OK\r\n"
    );
    assert_eq!(
        command(&store, &waiters, &[b"EVALSHA", hash.as_bytes(), b"0"]),
        b"-NOSCRIPT No matching script. Please use EVAL.\r\n"
    );
    assert_eq!(
        command(&store, &waiters, &[b"EVAL", supplied, b"0"]),
        b"$8\r\nsupplied\r\n"
    );
}

#[test]
fn large_source_and_explicit_pinning_remain_available_until_flush() {
    let store = nazo_state::ByteStore::new(4);
    let waiters = Waiters::default();
    let payload = vec![b'x'; 70 * 1024];
    let mut source = b"return string.char(0,255)..'".to_vec();
    source.extend_from_slice(&payload);
    source.push(b'\'');
    let hash = script::digest(&source);
    let mut value = vec![0, 255];
    value.extend_from_slice(&payload);
    let mut expected = Vec::new();
    resp::bulk(&mut expected, Some(&value));
    assert_eq!(
        command(&store, &waiters, &[b"SCRIPT", b"LOAD", &source]),
        format!("$40\r\n{hash}\r\n").as_bytes()
    );
    for _ in 0..3 {
        assert_eq!(
            command(&store, &waiters, &[b"EVAL", &source, b"0"]),
            expected
        );
        assert_eq!(
            command(&store, &waiters, &[b"EVALSHA", hash.as_bytes(), b"0"]),
            expected
        );
    }
    // Real cache admission, without compiling unrelated 500 VMs merely to
    // exercise the established unpinned-source capacity boundary.
    for n in 0..501 {
        let other = format!("return {n}");
        waiters
            .scripts
            .remember(&script::digest(other.as_bytes()), other.as_bytes(), false);
    }
    assert_eq!(
        command(&store, &waiters, &[b"EVALSHA", hash.as_bytes(), b"0"]),
        expected
    );
    assert_eq!(
        command(&store, &waiters, &[b"SCRIPT", b"FLUSH", b"ASYNC"]),
        b"+OK\r\n"
    );
    assert_eq!(
        command(&store, &waiters, &[b"EVALSHA", hash.as_bytes(), b"0"]),
        b"-NOSCRIPT No matching script. Please use EVAL.\r\n"
    );
}

#[test]
fn every_prepared_vm_owns_charged_constants_and_recovers_from_its_quota_error() {
    let waiters = Waiters::default();
    let payload = vec![b'q'; 32 * 1024];
    let mut source = b"local text='".to_vec();
    source.extend_from_slice(&payload);
    source.extend_from_slice(b"'; return string.len(text)");
    // Compare the same existing fixed-bootstrap path on both sides. The
    // first host bootstrap fill is not a user-program GC allocation.
    drop(Vm::new(waiters.scripts.functions.bootstrap()).unwrap());
    let baseline = Vm::new(waiters.scripts.functions.bootstrap()).unwrap();
    baseline.lua.gc().collect().unwrap();
    let baseline_kib = baseline.lua.gc().count().unwrap();
    drop(baseline);
    for _ in 0..4 {
        arguments(&[b"EVAL", &source, b"0"], |args| {
            let mut out = Vec::new();
            let prepared = script::Prepared::new(&waiters.scripts, args, None, &mut out).unwrap();
            assert!(out.is_empty());
            let script::Program::Eval(vm, index) = &prepared.program else {
                panic!("EVAL must use an invocation-owned VM");
            };
            let live = Arc::downgrade(&vm.running);
            vm.lua.gc().collect().unwrap();
            let retained_kib = vm.lua.gc().count().unwrap();
            assert!(
                retained_kib >= baseline_kib + (payload.len() - 1024) as f64 / 1024.0,
                "each fresh heap must account its own string constant: {baseline_kib} -> {retained_kib}"
            );
            vm.lua
                .install_sandbox(omnilua::SandboxConfig {
                    instruction_limit: None,
                    memory_limit_bytes: Some(128 * 1024),
                    check_interval: 1000,
                    remove_globals: Vec::new(),
                })
                .unwrap();
            let failure = vm
                .lua
                .with_memory_budget(|| {
                    let _unaffordable = BudgetBuffer::<u8>::with_capacity(256 * 1024);
                    Ok(())
                })
                .unwrap_err();
            assert!(matches!(failure.kind(), omnilua::LuaError::Memory));
            drop(failure);
            vm.lua
                .install_sandbox(omnilua::SandboxConfig {
                    instruction_limit: None,
                    memory_limit_bytes: Some(64 * 1024 * 1024),
                    check_interval: 1000,
                    remove_globals: Vec::new(),
                })
                .unwrap();
            vm.sandbox.reset();
            assert_eq!(
                vm.functions.borrow()[*index].call::<_, usize>(()).unwrap(),
                payload.len()
            );
            drop(prepared);
            assert!(
                live.upgrade().is_none(),
                "cached compilation retained the VM owner"
            );
        });
    }
}
