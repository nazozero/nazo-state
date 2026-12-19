//! Scope ownership is exercised through nesting, retirement and real unwind.
use super::*;

fn current_is(record: &Arc<Record>) {
    CURRENT.with_borrow(|current| {
        assert!(Arc::ptr_eq(&current.as_ref().unwrap().record, record));
    });
    let origin = ORIGIN.get();
    assert_eq!((origin.first, origin.last), (record.id, record.id));
}

#[test]
fn nested_scope_restores_owners_and_origin_on_return_or_unwind() {
    for transaction in [false, true] {
        for unwind in [false, true] {
            assert!(CURRENT.with_borrow(Option::is_none));
            let original = ORIGIN.get();
            let outer = Arc::new(Hub::default());
            let inner = Arc::new(Hub::default());
            for hub in [&outer, &inner] {
                hub.enabled.store(!transaction, Ordering::Release);
                hub.registered.store(transaction, Ordering::Release);
            }
            let first = Record::new(11);
            let second = Record::new(22);
            let outside = outer.enter(&first, transaction);
            current_is(&first);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _inside = inner.enter(&second, transaction);
                current_is(&second);
                if unwind {
                    panic!("scope body unwind");
                }
            }));
            assert_eq!(result.is_err(), unwind);
            current_is(&first);
            assert_eq!(Arc::strong_count(&inner), 1);
            assert_eq!(Arc::strong_count(&second), 1);
            drop(outside);
            assert!(CURRENT.with_borrow(Option::is_none));
            let restored = ORIGIN.get();
            assert_eq!(
                (restored.first, restored.last),
                (original.first, original.last)
            );
            assert_eq!(Arc::strong_count(&outer), 1);
            assert_eq!(Arc::strong_count(&first), 1);
        }
    }
}

#[test]
fn inactive_scope_preserves_an_enclosing_active_owner() {
    let active = Arc::new(Hub::default());
    active.enabled.store(true, Ordering::Release);
    let idle = Arc::new(Hub::default());
    let first = Record::new(31);
    let second = Record::new(32);
    let _outside = active.enter(&first, false);
    for transaction in [false, true] {
        let inside = idle.enter(&second, transaction);
        current_is(&first);
        assert_eq!(Arc::strong_count(&idle), 1);
        assert_eq!(Arc::strong_count(&second), 1);
        drop(inside);
        current_is(&first);
    }
}
