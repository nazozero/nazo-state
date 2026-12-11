//! Bounded, service-owned encoded programs. No Lua or GC handle is retained.
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

pub(super) const MAX_IMAGE_BYTES: usize = 64 * 1024;
const MAX_RETAINED_BYTES: usize = 4 * 1024 * 1024;
const MAX_IMAGES: usize = 500;

/// Survives SCRIPT FLUSH so a caller holding an old image cannot obtain a
/// second allowance by flushing and repopulating the source cache.
#[derive(Default)]
pub(super) struct Retention {
    bytes: AtomicUsize,
    images: AtomicUsize,
}

impl Retention {
    pub(super) fn available(&self) -> usize {
        if self.images.load(Ordering::Relaxed) >= MAX_IMAGES {
            return 0;
        }
        MAX_IMAGE_BYTES.min(MAX_RETAINED_BYTES - self.bytes.load(Ordering::Relaxed))
    }

    pub(super) fn retain(self: &Arc<Self>, bytes: Vec<u8>) -> Option<Arc<Image>> {
        let capacity = bytes.capacity();
        if bytes.is_empty() || capacity > MAX_IMAGE_BYTES {
            return None;
        }
        self.images
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                (used < MAX_IMAGES).then_some(used + 1)
            })
            .ok()?;
        if self
            .bytes
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                used.checked_add(capacity)
                    .filter(|&next| next <= MAX_RETAINED_BYTES)
            })
            .is_err()
        {
            self.images.fetch_sub(1, Ordering::Relaxed);
            return None;
        }
        Some(Arc::new(Image {
            bytes,
            owner: self.clone(),
        }))
    }
}

pub(super) struct Image {
    bytes: Vec<u8>,
    owner: Arc<Retention>,
}

impl Image {
    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        let capacity = self.bytes.capacity();
        // Refund only after the payload allocation is actually relinquished.
        // Refunding in Drop and leaving the Vec for automatic field drop
        // would briefly allow another admitted image to exceed the bound.
        drop(std::mem::take(&mut self.bytes));
        self.owner.bytes.fetch_sub(capacity, Ordering::Relaxed);
        self.owner.images.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests;
