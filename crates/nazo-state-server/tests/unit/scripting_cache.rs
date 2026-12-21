use super::*;

#[test]
fn explicitly_loaded_scripts_have_a_separate_bounded_budget() {
    let cache = Cache::default();
    for n in 0..MAX_LOADED {
        assert!(
            cache
                .put(&n.to_le_bytes(), Admission::Load)
                .unwrap()
                .is_some()
        );
    }
    assert!(cache.put(b"overflow", Admission::Load).unwrap().is_none());
    let loaded = cache
        .put(&0usize.to_le_bytes(), Admission::Load)
        .unwrap()
        .unwrap();
    for n in 0..=MAX_EVAL {
        let source = format!("return {n}");
        assert!(
            cache
                .put(source.as_bytes(), Admission::Eval)
                .unwrap()
                .is_some()
        );
    }
    let scripts = cache.lock().unwrap();
    assert_eq!(scripts.entries.len(), MAX_LOADED + MAX_EVAL);
    assert_eq!(scripts.recent.len(), MAX_EVAL);
    assert!(scripts.entries.contains_key(&loaded));
    assert!(!scripts.entries.contains_key(&digest(b"return 0")));
}

#[test]
fn an_admitted_old_source_cannot_touch_a_reloaded_generation() {
    let cache = Cache::default();
    let id = cache.put(b"return 1", Admission::Eval).unwrap().unwrap();
    let old = cache.get(id).unwrap().unwrap();
    let retired = std::mem::take(&mut *cache.lock().unwrap());
    drop(retired);
    assert_eq!(cache.put(b"return 1", Admission::Eval).unwrap(), Some(id));
    let mut scripts = cache.lock().unwrap();
    scripts.refresh(id, Some(&old));
    assert_eq!(scripts.clock, 1);
    assert_eq!(old.as_ref(), b"return 1");
}

#[test]
fn multi_set_admission_checks_every_key_but_not_values() {
    let db = crate::memory::Memory::new(2);
    for verb in [b"MSET".as_slice(), b"MSETNX"] {
        let argv: Vec<_> = [verb, b"a", b"not-a-key", b"b", b"second-value"]
            .into_iter()
            .map(<[u8]>::to_vec)
            .collect();
        let run = |keys: &[&[u8]], read_only| {
            execute_nested(&db, keys, read_only, &argv, RespVersion::Resp2).unwrap()
        };
        assert_eq!(
            run(&[b"a"], false),
            Err("script accessed an undeclared key")
        );
        assert_eq!(
            run(&[b"a", b"b"], true),
            Err("command is not allowed in this script")
        );
        assert!(run(&[b"a", b"b"], false).is_ok());
    }
}

#[test]
fn acl_probe_and_calls_share_a_single_host_budget() {
    let script = Script::compile(
        br"
            for i = 1, 255 do assert(redis.acl_check_cmd('PING')) end
            redis.call('PING')
            local ok = pcall(redis.acl_check_cmd, 'PING')
            assert(not ok)
            return 1
        ",
        &[],
        &[],
    )
    .unwrap();
    let mut executions = 0;
    let reply = script
        .run(
            cjson::Config::default(),
            |_, args, _| {
                assert_eq!(args.len(), 1);
                assert_eq!(args[0].as_slice(), b"PING");
                executions += 1;
                Ok(Value::Integer(1))
            },
            |value, inner| {
                let mut out = Vec::new();
                replies::write(&mut out, RespVersion::Resp2, inner, value)?;
                Ok(out)
            },
        )
        .unwrap();
    assert_eq!(reply, b":1\r\n");
    assert_eq!(executions, 1);
}

#[test]
fn staged_cache_requires_successful_publication() {
    let live = Cache::default();
    let outside = live.put(b"return 1", Admission::Load).unwrap().unwrap();
    let candidate = digest(b"return 2");
    {
        let txn = live.stage(true).unwrap();
        assert!(live.admission.try_read().is_err());
        txn.view().put(b"return 2", Admission::Load).unwrap();
        assert!(txn.view().get(candidate).unwrap().is_some());
        // Bypass admission only in this fixture to inspect the untouched live map.
        assert!(live.get(candidate).unwrap().is_none());
    }
    assert!(live.get(candidate).unwrap().is_none());
    {
        let txn = live.stage(true).unwrap();
        txn.view().put(b"return 2", Admission::Load).unwrap();
        txn.publish(&crate::memory::Memory::new(2)).unwrap();
    }
    assert!(live.admission.try_read().is_ok());
    assert!(live.get(outside).unwrap().is_some());
    assert!(live.get(candidate).unwrap().is_some());
}
