//! Test-only scheduling at the real Native fast-path and overlap boundaries.
//! There is no hook, branch, allocation or TLS access in a non-test build.
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Point {
    BeforePut,
    BeforeMany,
    #[cfg(target_os = "linux")]
    Queued,
    #[cfg(target_os = "linux")]
    BeforeAppend,
}

pub(crate) type Hook = (Point, Box<dyn FnOnce() + Send>);

thread_local! {
    static HOOKS: RefCell<VecDeque<Hook>> = const { RefCell::new(VecDeque::new()) };
    static IDMP_DUE: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn take_idmp_due() -> bool {
    IDMP_DUE.replace(false)
}

/// Make the next real maintenance tick eligible without sleeping for the
/// one-second producer maintenance rate. This does not create alarms, alter
/// data/deadlines, or discover unregistered values.
pub(crate) fn due_idmp<R>(run: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            IDMP_DUE.set(self.0);
        }
    }
    let _restore = Restore(IDMP_DUE.replace(true));
    let result = run();
    assert!(
        !IDMP_DUE.get(),
        "maintenance did not reach its producer tick"
    );
    result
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
