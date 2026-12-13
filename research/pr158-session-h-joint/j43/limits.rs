#[test]
fn registered_observation_restores_its_owner_and_releases_it_with_the_client() {
    fn scope(registry: &Registry, record: &Arc<Record>) -> Scope {
        enter(
            registry, record,
            #[cfg(feature = "cluster")]
            &None,
        )
    }
    fn check(registry: &Registry) {
        CONTEXT.with_borrow(|ctx| {
            assert!(std::ptr::eq(ctx.as_ref().unwrap().stats(),registry.diagnostics.as_ref()));
        });
    }
    let home = Registry::default();
    let other = Registry::default();
    let client = Record::new(123);
    let weak = Arc::downgrade(&home.diagnostics);
    {
        let _guard = scope(&other, &client);
        home.register(&client);
        check(&other);
    }
    let owners = Arc::strong_count(&home.diagnostics);
    {
        let _guard=scope(&home,&client);
        assert_eq!(Arc::strong_count(&home.diagnostics),owners);
        let inspected = Cell::new(false);
        let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
            let _nested=scope(&other,&client);
            check(&other);
            inspected.set(true);
            panic!("unwind nested observation");
        }));
        assert!(result.is_err() && inspected.get());
        check(&home);
    }
    assert!(CONTEXT.with_borrow(Option::is_none));
    drop(home);
    assert!(weak.upgrade().is_some());
    drop(client);
    assert!(weak.upgrade().is_none());
}
