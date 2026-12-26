use super::EvalCache;

#[test]
fn unicode_patterns_keep_separate_full_and_partial_matches() {
    let cache = EvalCache::default();
    for _ in 0..2 {
        assert!(cache.regex(r"\p{L}+", false, "0字"));
        assert!(!cache.regex(r"\p{L}+", true, "0字"));
        assert!(cache.regex(r"\p{L}+", true, "字"));
        assert!(!cache.regex("[", false, "["));
    }
    for n in 0..70 {
        let s = n.to_string();
        assert!(cache.regex(&s, true, &s));
    }
    let patterns = cache.patterns.borrow();
    let [partial, full] = patterns.as_deref().unwrap();
    assert!(partial["["].is_none());
    assert_eq!(partial.len() + full.len(), 64);
}
