use std::{
    cell::RefCell,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};
const LIMIT: usize = 32 << 20;
const LOCAL: usize = 8 << 20;
static HELD: AtomicUsize = AtomicUsize::new(0);
#[derive(Default)]
struct Buffers {
    bytes: usize,
    slots: Vec<Vec<u8>>,
}
impl Drop for Buffers {
    fn drop(&mut self) {
        HELD.fetch_sub(self.bytes, Relaxed);
    }
}
impl Buffers {
    fn release(&mut self, i: usize) -> Vec<u8> {
        let v = self.slots.swap_remove(i);
        self.bytes -= v.capacity();
        HELD.fetch_sub(v.capacity(), Relaxed);
        v
    }
}
thread_local! {static BUFFERS:RefCell<Option<Buffers>>=const{RefCell::new(None)};}
pub(super) fn retire(mut v: Vec<u8>) {
    let n = v.capacity();
    if !(128 * 1024..=2 << 20).contains(&n) {
        return;
    }
    let _ = BUFFERS.try_with(|s| {
        let mut state = s.borrow_mut();
        let Some(b) = state.as_mut() else { return };
        if b.bytes + n <= LOCAL
            && HELD
                .try_update(Relaxed, Relaxed, |x| (x + n <= LIMIT).then_some(x + n))
                .is_ok()
        {
            b.bytes += n;
            v.clear();
            b.slots.push(v)
        }
    });
}
pub(super) fn take(n: usize) -> Option<Vec<u8>> {
    BUFFERS
        .try_with(|s| {
            let mut state = s.borrow_mut();
            let b = state.as_mut()?;
            let i = b.slots.iter().rposition(|x| x.capacity() == n)?;
            Some(b.release(i))
        })
        .ok()
        .flatten()
}
impl super::ByteStore {
    /// Called only by reactors with a periodic maintenance timer. Drain one
    /// retained allocation per tick or everything before indefinite sleep.
    #[doc(hidden)]
    pub fn maintain_buffers(sleep: bool) {
        BUFFERS.with(|s| {
            let mut state = s.borrow_mut();
            let b = state.get_or_insert_with(Buffers::default);
            while !b.slots.is_empty() {
                drop(b.release(b.slots.len() - 1));
                if !sleep {
                    break;
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ByteStore;
    #[test]
    fn capacity_is_exact_bounded_and_drained() {
        std::thread::spawn(|| {
            let n = 512 * 1024;
            retire(vec![1; n]);
            assert!(take(n).is_none());
            ByteStore::maintain_buffers(false);
            for _ in 0..32 {
                retire(vec![7; n]);
            }
            assert!(take(n - 1).is_none());
            let retained = || BUFFERS.with(|s| s.borrow().as_ref().unwrap().bytes);
            assert_eq!(retained(), LOCAL);
            assert!(take(n).unwrap().is_empty());
            ByteStore::maintain_buffers(false);
            assert_eq!(retained(), LOCAL - 2 * n);
            ByteStore::maintain_buffers(true);
            assert_eq!(retained(), 0);
        })
        .join()
        .unwrap()
    }
}
