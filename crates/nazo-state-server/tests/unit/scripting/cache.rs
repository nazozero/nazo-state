use super::*;

#[test]
fn explicitly_loaded_scripts_have_a_separate_bounded_budget() {
    let cache = Cache::default();
    for n in 0..MAX_LOADED {
        assert!(cache.load(&n.to_le_bytes()).unwrap().is_some());
    }
    assert!(cache.load(b"overflow").unwrap().is_none());
    let loaded = cache.load(&0usize.to_le_bytes()).unwrap().unwrap();
    for n in 0..=MAX_EVAL {
        let source = format!("return {n}");
        cache.record_eval(source.as_bytes()).unwrap();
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
    let id = cache.record_eval(b"return 1").unwrap();
    let old = cache.lock().unwrap().find(&id).unwrap().1.source.clone();
    let retired = std::mem::take(&mut *cache.lock().unwrap());
    drop(retired);
    assert_eq!(cache.record_eval(b"return 1").unwrap(), id);
    let mut scripts = cache.lock().unwrap();
    scripts.refresh(id, Some(&old));
    assert_eq!(scripts.clock, 1);
    assert_eq!(old.as_ref(), b"return 1");
}

#[test]
fn staged_cache_requires_successful_publication() {
    let live = Cache::default();
    let outside = live.load(b"return 1").unwrap().unwrap();
    let candidate = digest(b"return 2");
    {
        let txn = live.stage(true).unwrap();
        assert!(live.admission.try_read().is_err());
        txn.view().load(b"return 2").unwrap();
        assert!(txn.view().lock().unwrap().find(&candidate).is_some());
        // Bypass admission only in this fixture to inspect the untouched live map.
        assert!(live.lock().unwrap().find(&candidate).is_none());
    }
    assert!(live.lock().unwrap().find(&candidate).is_none());
    {
        let txn = live.stage(true).unwrap();
        txn.view().load(b"return 2").unwrap();
        txn.publish().unwrap();
    }
    assert!(live.admission.try_read().is_ok());
    assert!(live.lock().unwrap().find(&outside).is_some());
    assert!(live.lock().unwrap().find(&candidate).is_some());
}

#[test]
fn repeated_eval_refreshes_only_evictable_scripts() {
    let cache = Cache::default();
    let pinned = cache.load(b"return -1").unwrap().unwrap();
    for n in 0..MAX_EVAL {
        cache.record_eval(format!("return {n}").as_bytes()).unwrap();
    }
    let first = cache.record_eval(b"return 0").unwrap();
    assert_eq!(first, digest(b"return 0"));
    assert_eq!(cache.record_eval(b"return -1").unwrap(), pinned);
    cache.record_eval(b"return 'new'").unwrap();
    let scripts = cache.lock().unwrap();
    assert_eq!(scripts.recent.len(), MAX_EVAL);
    assert!(scripts.entries[&pinned].rank.is_none());
    assert!(scripts.entries.contains_key(&first));
    assert!(!scripts.entries.contains_key(&digest(b"return 1")));
}
