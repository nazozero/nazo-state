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
