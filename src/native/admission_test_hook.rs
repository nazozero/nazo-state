//! Test-only scheduling at the real Native fast-path and overlap boundaries.
//! There is no hook, branch, allocation or TLS access in a non-test build.
use std::{cell::RefCell, collections::VecDeque};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Point {
    BeforePut,
    Queued,
    BeforeAppend,
}

pub(crate) type Hook = (Point, Box<dyn FnOnce() + Send>);

thread_local! {
    static HOOKS: RefCell<VecDeque<Hook>> = const { RefCell::new(VecDeque::new()) };
}

pub(crate) fn run(point: Point) {
    let hook = HOOKS.with_borrow_mut(|hooks| {
        hooks
            .front()
            .is_some_and(|(next, _)| *next == point)
            .then(|| hooks.pop_front().unwrap().1)
    });
    if let Some(hook) = hook {
        hook();
    }
}

pub(crate) fn with<R>(hooks: Vec<Hook>, execute: impl FnOnce() -> R) -> R {
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            HOOKS.with_borrow_mut(VecDeque::clear);
        }
    }
    HOOKS.with_borrow_mut(|current| {
        assert!(current.is_empty(), "nested admission scheduling fixture");
        *current = hooks.into();
    });
    let _clear = Clear;
    let result = execute();
    HOOKS.with_borrow(|hooks| assert!(hooks.is_empty(), "unreached admission boundary"));
    result
}
