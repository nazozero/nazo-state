//! In-process byte KV reactor for WASI Preview 1. Each instance owns one engine.

#[cfg(any(test, all(target_arch = "wasm32", target_os = "wasi")))]
mod reactor {
    use nazo_state::{ByteStore, Change};

    pub(super) struct Reactor {
        store: ByteStore,
        pub(super) key: Vec<u8>,
        pub(super) value: Vec<u8>,
    }

    impl Reactor {
        pub(super) fn new() -> Self {
            Self {
                // The Preview 1 reactor is called synchronously with one guest thread.
                store: ByteStore::new(1),
                key: Vec::new(),
                value: Vec::new(),
            }
        }

        pub(super) fn set(&mut self) {
            let value = std::mem::take(&mut self.value);
            self.store
                .update(&self.key, |_| (Change::set(value), ()))
                .expect("in-memory update");
        }

        pub(super) fn read(&self, output: impl FnOnce(&[u8])) -> bool {
            self.store.read(&self.key, |current| match current {
                Some(value) => {
                    output(value);
                    true
                }
                None => false,
            })
        }

        pub(super) fn delete(&self) -> bool {
            self.store.delete(&self.key).expect("in-memory delete")
        }
    }

    // Only initialized bytes are handed to the host. Zero denotes allocation
    // failure, even for empty input (Vec's empty pointer is non-null).
    pub(super) fn prepare(buffer: &mut Vec<u8>, len: usize) -> *mut u8 {
        if buffer
            .try_reserve_exact(len.saturating_sub(buffer.len()))
            .is_err()
        {
            return std::ptr::null_mut();
        }
        buffer.resize(len, 0);
        buffer.as_mut_ptr()
    }
}

#[cfg(all(target_arch = "wasm32", target_os = "wasi"))]
mod wasm {
    use super::reactor::{Reactor, prepare};
    use std::cell::RefCell;

    thread_local! {
        static STATE: RefCell<Reactor> = RefCell::new(Reactor::new());
    }

    #[link(wasm_import_module = "nazo")]
    unsafe extern "C" {
        /// Copy these bytes to an owned host result before returning.
        fn emit(pointer: *const u8, len: usize);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn nazo_key(len: usize) -> *mut u8 {
        STATE.with_borrow_mut(|state| prepare(&mut state.key, len))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn nazo_value(len: usize) -> *mut u8 {
        STATE.with_borrow_mut(|state| prepare(&mut state.value, len))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn nazo_set() {
        STATE.with_borrow_mut(Reactor::set);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn nazo_get() -> bool {
        STATE.with_borrow(|state| {
            state.read(|value| {
                // SAFETY: the instance adapter synchronously copies the live
                // slice, without mutating guest memory or re-entering the guest.
                unsafe { emit(value.as_ptr(), value.len()) }
            })
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn nazo_delete() -> bool {
        STATE.with_borrow(Reactor::delete)
    }
}

#[cfg(test)]
mod tests {
    use super::reactor::{Reactor, prepare};

    #[test]
    fn callbacks_distinguish_empty_from_missing_and_instances_are_isolated() {
        let mut a = Reactor::new();
        let b = Reactor::new();
        assert!(!prepare(&mut a.key, 0).is_null());
        assert!(!a.read(|_| panic!("missing key")));
        a.set();
        assert!(a.read(|v| assert!(v.is_empty())));
        assert!(!b.read(|_| panic!("another instance's key")));
        assert!(!prepare(&mut a.value, 131_072).is_null());
        a.value.fill(0xff);
        a.set();
        assert!(a.read(|value| assert!(value.len() == 131_072 && value.iter().all(|b| *b == 255))));
        assert!(a.delete());
        assert!(!a.delete());
        assert!(prepare(&mut a.key, usize::MAX).is_null());
    }
}
