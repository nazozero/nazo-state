//! A worker owns one page of descriptors and 32 4-KiB receive buffers.
use io_uring::{IoUring, types::BufRingEntry};
use std::io;

const COUNT: u16 = 32;
const BLOCK: usize = 4096;
pub(super) const GROUP: u16 = 1;
const SIZE: usize = (COUNT as usize + 1) * BLOCK;

pub(super) struct Buffers {
    base: *mut u8,
    tail: u16,
}

impl Buffers {
    pub(super) fn new(driver: &IoUring) -> io::Result<Self> {
        // SAFETY: private anonymous mapping, page aligned and kept until unregister.
        let base = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                SIZE,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_ANONYMOUS | libc::MAP_PRIVATE,
                -1,
                0,
            )
        };
        if base == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let mut pool = Self {
            base: base.cast(),
            tail: 0,
        };
        // SAFETY: COUNT is a power of two, its descriptors fit in the first page.
        if let Err(e) = unsafe {
            driver
                .submitter()
                .register_buf_ring_with_flags(base as u64, COUNT, GROUP, 0)
        } {
            pool.release();
            return Err(e);
        }
        for bid in 0..COUNT {
            pool.recycle(bid);
        }
        Ok(pool)
    }

    fn block(&self, bid: u16) -> *mut u8 {
        assert!(bid < COUNT);
        self.base.wrapping_add((usize::from(bid) + 1) * BLOCK)
    }

    pub(super) fn consume(&mut self, bid: u16, n: usize, use_bytes: impl FnOnce(&[u8])) {
        assert!(n <= BLOCK);
        // SAFETY: the CQE grants exclusive ownership of the initialized prefix
        // until recycle publishes this id again.
        use_bytes(unsafe { std::slice::from_raw_parts(self.block(bid), n) });
        self.recycle(bid);
    }

    fn recycle(&mut self, bid: u16) {
        let addr = self.block(bid) as u64;
        let base = self.base.cast::<BufRingEntry>();
        // SAFETY: only the producer writes the next vacant descriptor. Publish
        // the tail with release ordering after setting all three fields.
        unsafe {
            let entry = &mut *base.add(usize::from(self.tail & (COUNT - 1)));
            entry.set_addr(addr);
            entry.set_len(BLOCK as u32);
            entry.set_bid(bid);
            self.tail = self.tail.wrapping_add(1);
            BufRingEntry::publish_tail(base, self.tail);
        }
    }

    pub(super) fn release(&mut self) {
        // SAFETY: registration failed or the owner cancelled and unregistered.
        unsafe {
            libc::munmap(self.base.cast(), SIZE);
        }
    }
}
