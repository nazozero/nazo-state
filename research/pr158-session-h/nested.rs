
#[test]
fn nested_observation_restores_visibility_on_cancel_and_unwind() {
    let registry = Registry::default();
    let record = Record::new(123);
    let spans = [(0, 4)];
    let parent = Args::from_spans(b"EXEC", &spans);
    let child = Args::from_spans(b"PING", &spans);
    let _scope = enter(
        &registry,
        &record,
        #[cfg(feature = "cluster")]
        &None,
    );
    let outer = Probe::start(parent);
    Probe::start(parent).location(7, true).cancel();
    let assert_parent = || {
        let a = ACTIVE.get().unwrap();
        assert!(a.transaction && a.script);
        assert_eq!(a.database, Some(7));
    };
    assert_parent();
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _nested = Probe::start(child).location(8, false);
        assert!(!ACTIVE.get().unwrap().transaction);
        panic!("unwind child");
    }));
    assert!(panic.is_err());
    assert_parent();
    Probe::start(child).cancel();
    assert_parent();
    Probe::start(child).finish(child, b"+PONG\r\n", 0);
    assert_parent();
    outer.finish(parent, b"*1\r\n+PONG\r\n", 0);
    assert!(ACTIVE.get().is_none());
}
