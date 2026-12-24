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
pub(super) fn retire(v: Vec<u8>) {
    let n = v.capacity();
    if n < 128 * 1024 {
        return;
    }
    let mut v = Some(v);
    if n <= 2 << 20 {
        let _ = BUFFERS.try_with(|s| {
            let mut state = s.borrow_mut();
            let Some(b) = state.as_mut() else { return };
            if b.bytes + n <= LOCAL
                && HELD
                    .try_update(Relaxed, Relaxed, |x| (x + n <= LIMIT).then_some(x + n))
                    .is_ok()
            {
                let mut buf = v.take().unwrap();
                b.bytes += n;
                buf.clear();
                b.slots.push(buf);
            }
        });
    }
    #[cfg(target_os = "linux")]
    if let Some(mut discarded) = v {
        discarded.clear();
        nazo_linux_io::discard_anon(discarded.spare_capacity_mut());
    }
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
                let mut v = b.release(b.slots.len() - 1);
                #[cfg(target_os = "linux")]
                nazo_linux_io::discard_anon(v.spare_capacity_mut());
                drop(v);
                if !sleep {
                    break;
                }
            }
        })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/byte_memory/reuse.rs"]
mod tests;
