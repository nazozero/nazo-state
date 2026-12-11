use super::*;
use crate::{script, session::Waiters};

fn call(store: &nazo_state::ByteStore, waiters: &Waiters, parts: &[&[u8]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut spans = Vec::new();
    for part in parts {
        let start = bytes.len();
        bytes.extend_from_slice(part);
        spans.push((start, bytes.len()));
    }
    let mut out = Vec::new();
    assert!(
        script::run(
            store,
            nazo_state::DatabaseId(0),
            Args::from_spans(&bytes, &spans),
            RespVersion::Resp2,
            waiters,
            &mut out
        )
        .unwrap()
    );
    out
}

#[test]
fn failed_internal_image_uses_source_once_and_respects_source_eviction() {
    let store = nazo_state::ByteStore::new(4);
    let waiters = Waiters::default();
    let source = b"return redis.call('INCR',KEYS[1])";
    let hash = script::digest(source);
    for expected in [b":1\r\n", b":2\r\n"] {
        assert_eq!(
            call(&store, &waiters, &[b"EVAL", source, b"1", b"counter"]),
            expected
        );
    }
    let original = waiters
        .scripts
        .cache
        .lock()
        .unwrap()
        .images
        .as_ref()
        .unwrap()[&hash]
        .clone();
    assert!(original.bytes().starts_with(b"\x1bLua"));
    waiters.scripts.forget_image(&hash, &original);
    drop(original);
    // This is a private malformed-artifact fault, not a user binary-input path.
    waiters
        .scripts
        .remember_image(&hash, source, b"\x1bBAD".to_vec());
    let bad = waiters
        .scripts
        .cache
        .lock()
        .unwrap()
        .images
        .as_ref()
        .unwrap()[&hash]
        .clone();
    assert_eq!(
        call(
            &store,
            &waiters,
            &[b"EVALSHA", hash.as_bytes(), b"1", b"counter"]
        ),
        b":3\r\n"
    );
    let replaced = waiters
        .scripts
        .cache
        .lock()
        .unwrap()
        .images
        .as_ref()
        .unwrap()[&hash]
        .clone();
    assert!(!Arc::ptr_eq(&bad, &replaced));
    assert!(replaced.bytes().starts_with(b"\x1bLua"));
    // Verify that the admitted producer output is actually loadable, so a
    // source fallback on every hit cannot masquerade as a working archive.
    let consumer = Vm::new(waiters.scripts.functions.bootstrap()).unwrap();
    consumer.compile_image(replaced.bytes()).unwrap();
    let consumer_gone = Arc::downgrade(&consumer.running);
    drop(consumer);
    assert!(consumer_gone.upgrade().is_none());
    let gone = Arc::downgrade(&bad);
    drop(bad);
    assert!(gone.upgrade().is_none());
    assert_eq!(
        call(
            &store,
            &waiters,
            &[b"EVALSHA", hash.as_bytes(), b"1", b"counter"]
        ),
        b":4\r\n"
    );
    drop(replaced);
    let image = waiters
        .scripts
        .cache
        .lock()
        .unwrap()
        .images
        .as_ref()
        .unwrap()[&hash]
        .clone();
    let gone = Arc::downgrade(&image);
    drop(image);
    for n in 0..501 {
        let other = format!("return {n}");
        waiters
            .scripts
            .remember(&script::digest(other.as_bytes()), other.as_bytes(), false);
    }
    assert!(
        gone.upgrade().is_none(),
        "source eviction retained its encoded image"
    );
    assert_eq!(
        call(
            &store,
            &waiters,
            &[b"EVALSHA", hash.as_bytes(), b"1", b"counter"]
        ),
        b"-NOSCRIPT No matching script. Please use EVAL.\r\n"
    );
}

#[test]
fn optional_export_refusal_keeps_the_original_compilation_usable() {
    let bootstrap = Bootstrap::default();
    let vm = Vm::new(&bootstrap).unwrap();
    let function = vm.compile(b"return 41").unwrap();
    assert!(vm.export_image(function, 0).is_none());
    let (encoded, reservation) = vm
        .export_image(function, super::super::compiled::MAX_IMAGE_BYTES)
        .unwrap();
    vm.lua
        .install_sandbox(omnilua::SandboxConfig {
            instruction_limit: None,
            memory_limit_bytes: Some(0),
            check_interval: 1000,
            remove_globals: Vec::new(),
        })
        .unwrap();
    assert!(
        vm.export_image(function, super::super::compiled::MAX_IMAGE_BYTES)
            .is_none()
    );
    let rejected = vm.compile_image(&encoded).unwrap_err();
    assert!(
        !rejected.syntax,
        "a quota rejection is not malformed bytecode"
    );
    assert_eq!(vm.functions.borrow().len(), 1);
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
        vm.functions.borrow()[function].call::<_, i64>(()).unwrap(),
        41
    );
    drop(encoded);
    drop(reservation);
    let live = Arc::downgrade(&vm.running);
    drop(vm);
    assert!(live.upgrade().is_none());
}
