//! Preallocation accounting for buffers outside collected Lua objects.
//!
//! A budget rejection unwinds only ordinary Rust frames, never an allocator
//! callback. The VM protected-call boundary translates this private signal to
//! Lua's preallocated memory error. No allocation is attempted after rejection.
use crate::{with_current_heap, Heap};
use std::{
    cell::Cell,
    ops::{Deref, DerefMut},
    rc::{Rc, Weak},
};

#[derive(Debug)]
pub struct MemoryLimit;

impl MemoryLimit {
    pub fn raise() -> ! {
        with_current_heap(|heap| {
            if let Some(heap) = heap {
                heap.memory_tripped.set(true);
            }
        });
        // Unlike panic_any this control-flow unwind does not invoke the
        // process panic hook. A zero-sized payload itself allocates no memory.
        std::panic::resume_unwind(Box::new(Self))
    }
}

/// Charge a temporary allocation to the currently active Lua heap. This guard
/// never leaves the VM's owning thread and refunds its exact charge on Drop.
#[derive(Default)]
pub struct Reservation {
    heap: Option<Weak<Heap>>,
    bytes: Cell<usize>,
    collection: bool,
}

impl Reservation {
    pub fn for_current(bytes: usize) -> Self {
        let heap = with_current_heap(|heap| heap.map(Rc::downgrade));
        let collection = heap.as_ref().and_then(Weak::upgrade)
            .is_some_and(|heap| heap.in_collection_budget());
        let out = Self {
            heap,
            bytes: Cell::new(0),
            collection,
        };
        out.resize(bytes);
        out
    }
    pub fn for_heap(heap: &Rc<Heap>, bytes: usize) -> Self {
        let out = Self {
            heap: Some(Rc::downgrade(heap)),
            bytes: Cell::new(0),
            collection: false,
        };
        out.resize(bytes);
        out
    }
    pub fn bytes(&self) -> usize {
        self.bytes.get()
    }
    pub fn resize(&self, bytes: usize) {
        if let Some(heap) = self.heap.as_ref().and_then(Weak::upgrade) {
            if bytes > self.bytes.get() {
                if self.collection {
                    heap.check_collection_memory(bytes - self.bytes.get());
                } else {
                    heap.check_memory(bytes - self.bytes.get());
                }
                heap.reserved
                    .set(heap.reserved.get() + bytes - self.bytes.get());
            } else {
                heap.reserved
                    .set(heap.reserved.get() - (self.bytes.get() - bytes));
            }
            if self.collection {
                heap.collection_bytes.set(heap.collection_bytes.get()
                    .saturating_add(bytes).saturating_sub(self.bytes.get()));
            }
        }
        self.bytes.set(bytes);
    }
    /// Check the peak while a replacement allocation and the old buffer
    /// coexist. Unlike resize, this does not transfer the retained charge.
    pub fn check_replacement(&self, bytes: usize) {
        if let Some(heap) = self.heap.as_ref().and_then(Weak::upgrade) {
            if self.collection {
                heap.check_collection_memory(bytes);
            } else {
                heap.check_memory(bytes);
            }
        }
    }
}
impl std::fmt::Debug for Reservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reservation")
            .field("bytes", &self.bytes.get())
            .finish()
    }
}
impl Drop for Reservation {
    fn drop(&mut self) {
        if let Some(heap) = self.heap.as_ref().and_then(Weak::upgrade) {
            heap.reserved
                .set(heap.reserved.get().saturating_sub(self.bytes.get()));
            if self.collection {
                heap.collection_bytes.set(heap.collection_bytes.get().saturating_sub(self.bytes.get()));
            }
        }
    }
}

pub fn check(bytes: usize) {
    with_current_heap(|heap| {
        if let Some(heap) = heap {
            heap.check_memory(bytes);
        }
    });
}
pub fn can_reserve(bytes: usize) -> bool {
    with_current_heap(|heap| heap.is_none_or(|heap| heap.can_reserve_memory(bytes)))
}

/// A temporary Vec whose every capacity increase is checked before allocation.
/// It intentionally dereferences to a slice, so callers cannot accidentally
/// reach an unchecked Vec::push or Vec::reserve through DerefMut.
pub struct Buffer<T> {
    inner: Vec<T>,
    reservation: Reservation,
}
impl<T> Buffer<T> {
    pub fn new_persistent() -> Self {
        let mut reservation = Reservation::for_current(0);
        reservation.collection = false;
        Self { inner: Vec::new(), reservation }
    }
    pub fn with_capacity_persistent(capacity: usize) -> Self {
        let mut out = Self::new_persistent(); out.reserve_exact(capacity); out
    }
    pub fn new_in(heap: &Rc<Heap>) -> Self {
        Self { inner: Vec::new(), reservation: Reservation::for_heap(heap, 0) }
    }
    pub fn new() -> Self {
        Self {
            inner: Vec::new(),
            reservation: Reservation::for_current(0),
        }
    }
    pub fn with_capacity(capacity: usize) -> Self {
        let mut out = Self::new();
        out.reserve_exact(capacity);
        out
    }
    pub fn reuse_or_new(inner: Vec<T>) -> Self {
        let bytes = inner.capacity().checked_mul(std::mem::size_of::<T>());
        let fits = bytes.is_some_and(|bytes| {
            with_current_heap(|heap| heap.is_none_or(|heap| heap.can_reserve_memory(bytes)))
        });
        if fits {
            Self::from_vec(inner)
        } else {
            drop(inner);
            Self::new()
        }
    }
    pub fn from_slice(values: &[T]) -> Self
    where
        T: Clone,
    {
        let mut out = Self::with_capacity(values.len());
        out.extend_from_slice(values);
        out
    }
    pub fn from_vec(inner: Vec<T>) -> Self {
        let bytes = inner
            .capacity()
            .checked_mul(std::mem::size_of::<T>())
            .unwrap_or_else(|| MemoryLimit::raise());
        Self {
            reservation: Reservation::for_current(bytes),
            inner,
        }
    }
    pub fn into_vec(mut self) -> Vec<T> {
        std::mem::take(&mut self.inner)
    }
    /// Transfer the allocation and its existing charge together. The caller
    /// keeps the reservation until the receiving API has consumed the Vec;
    /// no second reservation or uncharged intermediate allocation is needed.
    pub fn into_parts(self) -> (Vec<T>, Reservation) {
        (self.inner, self.reservation)
    }
    pub fn release_budget(&self) {
        self.reservation.resize(0);
    }
    pub fn capacity(&self) -> usize {
        self.inner.capacity()
    }
    pub fn as_slice(&self) -> &[T] {
        &self.inner
    }
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.inner
    }
    pub fn shrink_to_fit(&mut self) {
        self.inner.shrink_to_fit();
        self.reservation.resize(
            self.inner
                .capacity()
                .saturating_mul(std::mem::size_of::<T>()),
        );
    }
    pub fn clear(&mut self) {
        self.inner.clear();
    }
    pub fn dedup(&mut self) where T: PartialEq {
        self.inner.dedup();
    }
    pub fn truncate(&mut self, len: usize) {
        self.inner.truncate(len);
    }
    pub fn drain<R: std::ops::RangeBounds<usize>>(&mut self, range: R) -> std::vec::Drain<'_, T> {
        self.inner.drain(range)
    }
    pub fn into_boxed_slice(self) -> Box<[T]> {
        self.reservation
            .check_replacement(self.inner.len().saturating_mul(std::mem::size_of::<T>()));
        let Self {
            inner,
            reservation: _reservation,
        } = self;
        inner.into_boxed_slice()
    }
    pub fn pop(&mut self) -> Option<T> {
        self.inner.pop()
    }
    pub fn remove(&mut self, index: usize) -> T {
        self.inner.remove(index)
    }
    pub fn swap_remove(&mut self, index: usize) -> T {
        self.inner.swap_remove(index)
    }
    pub fn reserve_exact(&mut self, additional: usize) {
        let required = self
            .inner
            .len()
            .checked_add(additional)
            .unwrap_or_else(|| MemoryLimit::raise());
        if required <= self.inner.capacity() {
            return;
        }
        let bytes = required
            .checked_mul(std::mem::size_of::<T>())
            .unwrap_or_else(|| MemoryLimit::raise());
        self.reservation.check_replacement(bytes);
        let previous = self.reservation.bytes();
        self.reservation.resize(bytes);
        if self.inner.try_reserve_exact(additional).is_err() {
            self.reservation.resize(previous);
            MemoryLimit::raise();
        }
        debug_assert!(self.inner.capacity() >= required);
        let actual = self
            .inner
            .capacity()
            .checked_mul(std::mem::size_of::<T>())
            .unwrap_or_else(|| MemoryLimit::raise());
        self.reservation.resize(actual);
    }
    pub fn reserve(&mut self, additional: usize) {
        let required = self
            .inner
            .len()
            .checked_add(additional)
            .unwrap_or_else(|| MemoryLimit::raise());
        if required <= self.inner.capacity() {
            return;
        }
        let desired = required.max(self.inner.capacity().saturating_mul(2)).max(4);
        self.reserve_exact(desired - self.inner.len());
    }
    pub fn try_reserve(
        &mut self,
        additional: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        self.reserve(additional);
        Ok(())
    }
    pub fn push(&mut self, value: T) {
        self.reserve(1);
        self.inner.push(value);
    }
    pub fn insert(&mut self, index: usize, value: T) {
        self.reserve(1);
        self.inner.insert(index, value);
    }
    pub fn resize_with(&mut self, len: usize, f: impl FnMut() -> T) {
        self.reserve(len.saturating_sub(self.inner.len()));
        self.inner.resize_with(len, f);
    }
    pub fn retain(&mut self, f: impl FnMut(&T) -> bool) {
        self.inner.retain(f);
    }
}
impl<T: Clone> Buffer<T> {
    pub fn extend_from_slice(&mut self, values: &[T]) {
        self.reserve(values.len());
        self.inner.extend_from_slice(values);
    }
    pub fn resize(&mut self, len: usize, value: T) {
        self.reserve(len.saturating_sub(self.inner.len()));
        self.inner.resize(len, value);
    }
}
impl<T> Default for Buffer<T> {
    fn default() -> Self {
        Self::new()
    }
}
impl<T: Clone> Clone for Buffer<T> {
    fn clone(&self) -> Self {
        let mut out = Self::with_capacity(self.len());
        out.extend_from_slice(self);
        out
    }
}
impl<T> Deref for Buffer<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.inner
    }
}
impl<T> DerefMut for Buffer<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.inner
    }
}
impl<T> AsRef<[T]> for Buffer<T> {
    fn as_ref(&self) -> &[T] {
        &self.inner
    }
}
impl<T> Extend<T> for Buffer<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, values: I) {
        let values = values.into_iter();
        self.reserve(values.size_hint().0);
        for value in values {
            self.push(value);
        }
    }
}
impl<T> FromIterator<T> for Buffer<T> {
    fn from_iter<I: IntoIterator<Item = T>>(values: I) -> Self {
        let mut out = Self::new();
        out.extend(values);
        out
    }
}
impl<'a, T> IntoIterator for &'a Buffer<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<'a, T> IntoIterator for &'a mut Buffer<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
impl<T: std::fmt::Debug> std::fmt::Debug for Buffer<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.fmt(f)
    }
}
impl std::io::Write for Buffer<u8> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub struct IntoIter<T> {
    inner: std::vec::IntoIter<T>,
    _reservation: Reservation,
}
impl<T> Iterator for IntoIter<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        self.inner.next()
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}
impl<T> DoubleEndedIterator for IntoIter<T> {
    fn next_back(&mut self) -> Option<T> {
        self.inner.next_back()
    }
}
impl<T> ExactSizeIterator for IntoIter<T> {}
impl<T> std::iter::FusedIterator for IntoIter<T> {}
impl<T> IntoIterator for Buffer<T> {
    type Item = T;
    type IntoIter = IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        let Self { inner, reservation } = self;
        IntoIter {
            inner: inner.into_iter(),
            _reservation: reservation,
        }
    }
}

impl<T: PartialEq> PartialEq for Buffer<T> {
    fn eq(&self, other: &Self) -> bool {
        self.inner == other.inner
    }
}
impl<T: Eq> Eq for Buffer<T> {}

/// Checked storage for VM metadata maps. The pinned hashbrown 0.17.2 layout
/// uses control groups of at most 16 bytes. The preflight includes complete
/// replacement buckets, control bytes and alignment padding; after allocation
/// its public allocation_size() reports the exact retained charge. Reserve replacement capacity before mutating entries.
pub struct Map<K, V, S = std::collections::hash_map::RandomState> {
    inner: hashbrown::HashMap<K, V, S>,
    reservation: Reservation,
}
impl<K, V, S: std::hash::BuildHasher + Default> Default for Map<K, V, S> {
    fn default() -> Self {
        Self {
            inner: hashbrown::HashMap::with_hasher(S::default()),
            reservation: Reservation::for_current(0),
        }
    }
}
impl<K, V, S: std::hash::BuildHasher + Default> Map<K, V, S> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn new_in(heap: &Rc<Heap>) -> Self {
        Self { inner: hashbrown::HashMap::with_hasher(S::default()), reservation: Reservation::for_heap(heap, 0) }
    }
}
impl<K: Eq + std::hash::Hash, V, S: std::hash::BuildHasher> Map<K, V, S> {
    pub fn bytes_for_entries(entries: usize) -> usize {
        if entries == 0 {
            return 0;
        }
        let slots = if entries < 4 {
            4
        } else if entries < 8 {
            8
        } else {
            entries
                .checked_mul(8)
                .and_then(|n| n.checked_add(6))
                .map(|n| n / 7)
                .and_then(usize::checked_next_power_of_two)
                .unwrap_or_else(|| MemoryLimit::raise())
        };
        slots
            .checked_mul(std::mem::size_of::<(K, V)>().saturating_add(1))
            .and_then(|n| n.checked_add(16 + std::mem::align_of::<(K, V)>()))
            .unwrap_or_else(|| MemoryLimit::raise())
    }
    pub fn reserve(&mut self, additional: usize) {
        let needed = self
            .inner
            .len()
            .checked_add(additional)
            .unwrap_or_else(|| MemoryLimit::raise());
        if needed <= self.inner.capacity() {
            return;
        }
        let target = needed.max(self.inner.capacity().saturating_mul(2));
        let bytes = Self::bytes_for_entries(target);
        self.reservation.check_replacement(bytes);
        let previous = self.reservation.bytes();
        self.reservation.resize(bytes);
        if self.inner.try_reserve(target - self.inner.len()).is_err() {
            self.reservation.resize(previous);
            MemoryLimit::raise();
        }
        let actual = self.inner.allocation_size();
        debug_assert!(actual <= bytes);
        self.reservation.resize(actual);
    }
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        if !self.inner.contains_key(&key) {
            self.reserve(1);
        }
        self.inner.insert(key, value)
    }
    pub fn get_mut<Q: ?Sized>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: std::borrow::Borrow<Q>,
        Q: std::hash::Hash + Eq,
    {
        self.inner.get_mut(key)
    }
    pub fn remove<Q: ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: std::borrow::Borrow<Q>,
        Q: std::hash::Hash + Eq,
    {
        self.inner.remove(key)
    }
    pub fn retain(&mut self, f: impl FnMut(&K, &mut V) -> bool) {
        self.inner.retain(f);
    }
    pub fn clear(&mut self) {
        self.inner.clear();
    }
}

/// Set with the same checked, precisely charged hashbrown allocation as Map.
pub struct Set<K, S = std::collections::hash_map::RandomState>(Map<K, (), S>);
impl<K, S: std::hash::BuildHasher + Default> Default for Set<K, S> {
    fn default() -> Self { Self(Map::default()) }
}
impl<K: Eq + std::hash::Hash, S: std::hash::BuildHasher + Default> Set<K, S> {
    pub fn new() -> Self { Self::default() }
    pub fn new_in(heap: &Rc<Heap>) -> Self { Self(Map::new_in(heap)) }
    pub fn with_capacity(capacity: usize) -> Self {
        let mut out = Self::new(); out.reserve(capacity); out
    }
    pub fn with_capacity_and_hasher(capacity: usize, _: S) -> Self { Self::with_capacity(capacity) }
    pub fn bytes_for_entries(entries: usize) -> usize { Map::<K, (), S>::bytes_for_entries(entries) }
    pub fn insert(&mut self, key: K) -> bool { self.0.insert(key, ()).is_none() }
    pub fn contains<Q: ?Sized + std::hash::Hash + Eq>(&self, key: &Q) -> bool where K: std::borrow::Borrow<Q> { self.0.contains_key(key) }
    pub fn reserve(&mut self, additional: usize) { self.0.reserve(additional); }
    pub fn capacity(&self) -> usize { self.0.capacity() }
    pub fn clear(&mut self) { self.0.clear(); }
    pub fn len(&self) -> usize { self.0.len() }
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
}
impl<K: Eq + std::hash::Hash, S: std::hash::BuildHasher + Default> Extend<K> for Set<K, S> {
    fn extend<I: IntoIterator<Item=K>>(&mut self, values: I) {
        let values = values.into_iter(); self.reserve(values.size_hint().0);
        for value in values { self.insert(value); }
    }
}
impl<K: Eq + std::hash::Hash, S: std::hash::BuildHasher + Default> FromIterator<K> for Set<K, S> {
    fn from_iter<I: IntoIterator<Item=K>>(values: I) -> Self { let mut out = Self::new(); out.extend(values); out }
}
impl<K, V, S> Deref for Map<K, V, S> {
    type Target = hashbrown::HashMap<K, V, S>;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl<T: std::hash::Hash> std::hash::Hash for Buffer<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.inner.hash(state);
    }
}
impl<T> std::borrow::Borrow<[T]> for Buffer<T> {
    fn borrow(&self) -> &[T] {
        &self.inner
    }
}
