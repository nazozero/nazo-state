//! Optional four-byte access words, stored beside hash buckets rather than rows.
use hashbrown::HashTable;
use std::{
    cell::Cell,
    marker::PhantomData,
    rc::Rc,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU8, AtomicU32, Ordering},
    },
    time::Instant,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccessMode {
    #[default]
    Disabled,
    Lru,
    Lfu,
    Lrm,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessConfig {
    pub mode: AccessMode,
    pub lfu_log_factor: u32,
    pub lfu_decay_minutes: u32,
}
impl AccessConfig {
    #[doc(hidden)]
    pub fn modified_word(previous: u32) -> u32 {
        (seconds() << 8) | if previous == 0 { 5 } else { previous & 255 }
    }
}
impl Default for AccessConfig {
    fn default() -> Self {
        Self {
            mode: AccessMode::Disabled,
            lfu_log_factor: 10,
            lfu_decay_minutes: 1,
        }
    }
}
#[derive(Clone, Debug)]
pub struct KeyMemory {
    pub allocated_bytes: usize,
    pub idle_seconds: u64,
    pub frequency: u8,
    pub no_evict: bool,
    pub expires_at: Option<Instant>,
    pub value_type: &'static str,
    pub encoding: &'static str,
}
#[derive(Clone, Debug)]
pub struct EvictionCandidate {
    pub key: Vec<u8>,
    pub metadata: KeyMemory,
}
/// Store-local allocation and access controls. Atomic totals are safe to read
/// while a transaction holds row guards; row inspection must use its own view.
pub trait MemoryIntrospection {
    fn access_config(&self) -> AccessConfig;
    fn configure_access(&self, config: AccessConfig) -> std::io::Result<()>;
    fn memory_usage(&self) -> std::io::Result<super::MemoryUsage>;
    fn key_memory(&self, key: &[u8]) -> std::io::Result<Option<KeyMemory>>;
    fn eviction_candidates(
        &self,
        cursor: u64,
        count: usize,
    ) -> std::io::Result<(u64, Vec<EvictionCandidate>)>;
    fn reclaim_memory(&self) -> std::io::Result<()>;
    /// Defer local compaction until the current row transaction releases its guards.
    fn defer_reclaim(&self) -> std::io::Result<()>;
    fn track_access(&self, word: u32) -> Option<Box<AccessState>>;
}
impl MemoryIntrospection for super::ByteStore {
    fn track_access(&self, word: u32) -> Option<Box<AccessState>> {
        (self.access_config().mode != AccessMode::Disabled).then(|| {
            Box::new(AccessState {
                word: AtomicU32::new(if word == 0 {
                    self.access.initial()
                } else {
                    word
                }),
                settings: self.access.clone(),
            })
        })
    }
    fn access_config(&self) -> AccessConfig {
        self.access_config()
    }
    fn configure_access(&self, config: AccessConfig) -> std::io::Result<()> {
        self.configure_access(config)
    }
    fn memory_usage(&self) -> std::io::Result<super::MemoryUsage> {
        Ok(self.memory_usage())
    }
    fn key_memory(&self, key: &[u8]) -> std::io::Result<Option<KeyMemory>> {
        Ok(self.key_memory(key))
    }
    fn eviction_candidates(
        &self,
        cursor: u64,
        count: usize,
    ) -> std::io::Result<(u64, Vec<EvictionCandidate>)> {
        self.eviction_candidates(cursor, count)
    }
    fn reclaim_memory(&self) -> std::io::Result<()> {
        self.reclaim_pending.store(false, Ordering::Release);
        self.shrink_to_fit();
        Ok(())
    }
    fn defer_reclaim(&self) -> std::io::Result<()> {
        self.reclaim_pending.store(true, Ordering::Release);
        Ok(())
    }
}
fn seconds() -> u32 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed().as_secs() as u32 & 0x00ff_ffff
}
fn age(word: u32) -> u32 {
    seconds().wrapping_sub(word >> 8) & 0x00ff_ffff
}
fn frequency(word: u32, decay: u32) -> u8 {
    let periods = (age(word) / 60).checked_div(decay).unwrap_or(0);
    (word as u8).saturating_sub(periods.min(255) as u8)
}
impl KeyMemory {
    /// Inspect an uncommitted transaction image without acquiring another row lock.
    pub fn from_entry(_key: &[u8], row: crate::EntryRef<'_, [u8]>, config: AccessConfig) -> Self {
        let word = row.access.map_or(row.access_word, |access| access.word());
        Self {
            allocated_bytes: row.allocated_bytes,
            idle_seconds: if config.mode == AccessMode::Disabled {
                0
            } else {
                u64::from(age(word))
            },
            frequency: if config.mode == AccessMode::Disabled {
                0
            } else {
                frequency(word, config.lfu_decay_minutes)
            },
            no_evict: row.no_evict,
            expires_at: row.expires_at,
            value_type: crate::native::value_type(row.value).unwrap_or("string"),
            encoding: "staged",
        }
    }
}
thread_local! {static CAPTURE:Cell<u32>=const{Cell::new(0)};static NO_TOUCH:Cell<u32>=const{Cell::new(0)};static CLIENT_NO_TOUCH:Cell<bool>=const{Cell::new(false)};static RANDOM:Cell<u64>=const{Cell::new(0x9e3779b97f4a7c15)};}
/// Keep physical transaction capture from counting as a user read. Borrowed
/// access handles still record each command against its guarded live counter.
pub struct AccessSnapshot(PhantomData<Rc<()>>);
impl AccessSnapshot {
    pub fn enter() -> Self {
        CAPTURE.set(
            CAPTURE
                .get()
                .checked_add(1)
                .expect("access snapshot nesting"),
        );
        Self(PhantomData)
    }
}
impl Drop for AccessSnapshot {
    fn drop(&mut self) {
        CAPTURE.set(CAPTURE.get() - 1);
    }
}
#[derive(Clone, Copy)]
pub struct AccessRef<'a> {
    word: &'a AtomicU32,
    settings: &'a Settings,
}
impl AccessRef<'_> {
    pub fn word(self) -> u32 {
        self.word.load(Ordering::Relaxed)
    }
    pub fn observe(self) -> u32 {
        self.settings.touch(self.word, false);
        self.word()
    }
    pub fn modified(self) {
        if self.settings.config().mode != AccessMode::Lfu {
            self.settings.touch(self.word, true);
        }
    }
}
/// A new private transaction image only needs an owned counter if it is read
/// again before publication. Ordinary new writes carry the inline Word variant.
pub struct AccessState {
    word: AtomicU32,
    settings: Arc<Settings>,
}
impl AccessState {
    pub fn reference(&self) -> AccessRef<'_> {
        AccessRef {
            word: &self.word,
            settings: &self.settings,
        }
    }
    pub fn word(&self) -> u32 {
        self.word.load(Ordering::Relaxed)
    }
}
impl std::fmt::Debug for AccessState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("AccessState").field(&self.word()).finish()
    }
}
#[derive(Debug, Default)]
pub enum AccessMetadata {
    #[default]
    Preserve,
    Word(u32),
    Tracked(Box<AccessState>),
}
impl AccessMetadata {
    pub fn allocated_bytes(&self) -> usize {
        if matches!(self, Self::Tracked(_)) {
            std::mem::size_of::<AccessState>()
        } else {
            0
        }
    }
    pub fn word(&self) -> Option<u32> {
        match self {
            Self::Preserve => None,
            Self::Word(word) => Some(*word),
            Self::Tracked(state) => Some(state.word()),
        }
    }
    pub fn reference(&self) -> Option<AccessRef<'_>> {
        match self {
            Self::Tracked(state) => Some(state.reference()),
            _ => None,
        }
    }
}

/// Suppress access updates while inspecting or replaying entries on this thread.
pub struct AccessNoTouch(PhantomData<Rc<()>>);
impl AccessNoTouch {
    #[doc(hidden)]
    pub fn is_active() -> bool {
        NO_TOUCH.get() != 0 || CLIENT_NO_TOUCH.get()
    }
    /// Replace the connection preference without overriding internal metadata
    /// peeks. EXEC may change CLIENT NO-TOUCH between two child commands.
    pub fn client(enabled: bool) -> impl Drop {
        struct Client(bool, PhantomData<Rc<()>>);
        impl Drop for Client {
            fn drop(&mut self) {
                CLIENT_NO_TOUCH.set(self.0);
            }
        }
        Client(CLIENT_NO_TOUCH.replace(enabled), PhantomData)
    }
    pub fn enter() -> Self {
        NO_TOUCH.set(NO_TOUCH.get().checked_add(1).expect("access scope nesting"));
        Self(PhantomData)
    }
}
impl Drop for AccessNoTouch {
    fn drop(&mut self) {
        NO_TOUCH.set(NO_TOUCH.get() - 1);
    }
}
fn random() -> u64 {
    RANDOM.with(|state| {
        let mut x = state.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        state.set(x);
        x
    })
}
pub(super) struct Settings {
    pub(super) transition: parking_lot::Mutex<()>,
    mode: AtomicU8,
    factor: AtomicU32,
    decay: AtomicU32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            transition: parking_lot::Mutex::new(()),
            mode: AtomicU8::new(0),
            factor: AtomicU32::new(10),
            decay: AtomicU32::new(1),
        }
    }
}
impl Settings {
    pub(super) fn config(&self) -> AccessConfig {
        AccessConfig {
            mode: match self.mode.load(Ordering::Relaxed) {
                1 => AccessMode::Lru,
                2 => AccessMode::Lfu,
                3 => AccessMode::Lrm,
                _ => AccessMode::Disabled,
            },
            lfu_log_factor: self.factor.load(Ordering::Relaxed),
            lfu_decay_minutes: self.decay.load(Ordering::Relaxed),
        }
    }
    pub(super) fn set(&self, config: AccessConfig) {
        self.factor.store(config.lfu_log_factor, Ordering::Relaxed);
        self.decay
            .store(config.lfu_decay_minutes, Ordering::Relaxed);
        self.mode.store(
            match config.mode {
                AccessMode::Disabled => 0,
                AccessMode::Lru => 1,
                AccessMode::Lfu => 2,
                AccessMode::Lrm => 3,
            },
            Ordering::Release,
        );
    }
    fn seconds(&self) -> u32 {
        seconds()
    }
    fn initial(&self) -> u32 {
        (self.seconds() << 8) | 5
    }
    fn age(&self, word: u32) -> u32 {
        age(word)
    }
    fn frequency(&self, word: u32) -> u8 {
        frequency(word, self.decay.load(Ordering::Relaxed))
    }
}
pub(super) struct Access {
    pub(super) settings: Arc<Settings>,
    words: Vec<AtomicU32>,
}
impl Access {
    pub(super) fn new(settings: Arc<Settings>, buckets: usize) -> Self {
        let value = settings.initial();
        Self {
            settings,
            words: (0..buckets).map(|_| AtomicU32::new(value)).collect(),
        }
    }
    pub(super) fn bytes(&self) -> usize {
        self.words.capacity() * std::mem::size_of::<AtomicU32>()
    }
    #[cfg(test)]
    pub(super) fn physical_word_capacity(&self) -> usize {
        self.words.capacity()
    }
    #[cfg(test)]
    pub(super) fn buckets(&self) -> usize {
        self.words.len()
    }
    pub(super) fn word(&self, index: usize) -> u32 {
        self.words[index].load(Ordering::Relaxed)
    }
    pub(super) fn set(&self, index: usize, value: u32) {
        self.words[index].store(value, Ordering::Relaxed);
    }
    pub(super) fn modified(&self, index: usize) {
        if self.settings.mode.load(Ordering::Relaxed) != 2 {
            self.touch(index, true);
        }
    }
    pub(super) fn reference(&self, index: usize) -> AccessRef<'_> {
        AccessRef {
            word: &self.words[index],
            settings: &self.settings,
        }
    }
    pub(super) fn observe(&self, index: usize) {
        if CAPTURE.get() != 0 {
            return;
        }
        self.touch(index, false);
    }
    fn touch(&self, index: usize, write: bool) {
        self.settings.touch(&self.words[index], write);
    }
    pub(super) fn summary(&self, index: usize) -> (u64, u8) {
        let word = self.word(index);
        (
            u64::from(self.settings.age(word)),
            self.settings.frequency(word),
        )
    }
}

/// Rebuild metadata along with precisely the rows whose physical buckets move.
/// Removing occupied buckets does not move the remaining entries in the pinned
/// hashbrown table. No key clone, value clone, fingerprint or second index is used.
pub(super) fn rehash<T>(
    rows: &mut HashTable<T>,
    access: &mut Access,
    capacity: usize,
    hasher: impl Fn(&T) -> u64,
) {
    let mut next = HashTable::with_capacity(capacity);
    let next_access = Access::new(access.settings.clone(), next.num_buckets());
    for i in 0..rows.num_buckets() {
        if let Ok(entry) = rows.get_bucket_entry(i) {
            let word = access.word(i);
            let row = entry.remove().0;
            let hash = hasher(&row);
            let target = next.insert_unique(hash, row, &hasher).bucket_index();
            next_access.set(target, word);
        }
    }
    *rows = next;
    *access = next_access;
}
#[inline]
pub(super) fn insert<T>(
    rows: &mut HashTable<T>,
    access: &mut Option<Box<Access>>,
    allocated: &mut usize,
    hash: u64,
    row: T,
    hasher: impl Fn(&T) -> u64,
) -> usize {
    // Hashbrown's capacity is len + growth_left. A non-full table cannot
    // allocate on this insertion; retain its existing counted capacity.
    if rows.len() == rows.capacity() {
        return insert_growing(rows, access, allocated, hash, row, hasher);
    }
    insert_ready(rows, access, hash, row, hasher)
}
#[inline(never)]
fn insert_growing<T>(
    rows: &mut HashTable<T>,
    access: &mut Option<Box<Access>>,
    allocated: &mut usize,
    hash: u64,
    row: T,
    hasher: impl Fn(&T) -> u64,
) -> usize {
    let resize = Resize::new(rows, access, allocated);
    if let Some(access) = resize.access {
        let capacity = resize.rows.len().saturating_mul(2).max(3);
        rehash(resize.rows, access, capacity, &hasher);
    }
    insert_ready(resize.rows, resize.access, hash, row, hasher)
}
fn insert_ready<T>(
    rows: &mut HashTable<T>,
    access: &mut Option<Box<Access>>,
    hash: u64,
    row: T,
    hasher: impl Fn(&T) -> u64,
) -> usize {
    let index = rows.insert_unique(hash, row, hasher).bucket_index();
    if let Some(access) = access {
        access.set(index, access.settings.initial());
    }
    index
}
pub(super) fn shrink<T>(
    rows: &mut HashTable<T>,
    access: &mut Option<Box<Access>>,
    allocated: &mut usize,
    hasher: impl Fn(&T) -> u64,
) {
    let resize = Resize::new(rows, access, allocated);
    if let Some(access) = resize.access {
        let capacity = resize.rows.len();
        rehash(resize.rows, access, capacity, hasher);
    } else {
        resize.rows.shrink_to_fit(hasher);
    }
}

// Only structural mutations need capacity inspection. Reconcile the installed
// objects on scope exit, including unwind, without retaining another ledger in
// a table or publishing before its original write guard is released.
struct Resize<'a, T> {
    rows: &'a mut HashTable<T>,
    access: &'a mut Option<Box<Access>>,
    allocated: &'a mut usize,
    before: usize,
}
impl<'a, T> Resize<'a, T> {
    fn new(
        rows: &'a mut HashTable<T>,
        access: &'a mut Option<Box<Access>>,
        allocated: &'a mut usize,
    ) -> Self {
        let before = rows.allocation_size() + access.as_ref().map_or(0, |a| a.bytes());
        Self {
            rows,
            access,
            allocated,
            before,
        }
    }
}
impl<T> Drop for Resize<'_, T> {
    fn drop(&mut self) {
        let after = self.rows.allocation_size() + self.access.as_ref().map_or(0, |a| a.bytes());
        *self.allocated = *self.allocated - self.before + after;
    }
}

pub(super) fn configure(
    slot: &mut Option<Box<Access>>,
    buckets: usize,
    settings: Option<Arc<Settings>>,
    allocated: &mut usize,
) {
    match settings {
        None => {
            if let Some(access) = slot.take() {
                *allocated -= std::mem::size_of::<Access>() + access.bytes();
            }
        }
        Some(settings) if slot.is_none() => {
            let access = Box::new(Access::new(settings, buckets));
            *allocated += std::mem::size_of::<Access>() + access.bytes();
            *slot = Some(access);
        }
        _ => {}
    }
}

/// Declared before row guards so reclamation runs only after they are released.
pub(super) struct ReclaimOnExit<'a>(pub(super) &'a super::ByteStore);
impl Drop for ReclaimOnExit<'_> {
    fn drop(&mut self) {
        if self.0.reclaim_pending.load(Ordering::Acquire)
            && self.0.reclaim_pending.swap(false, Ordering::AcqRel)
        {
            self.0.shrink_to_fit();
        }
    }
}

impl Settings {
    fn touch(&self, slot: &AtomicU32, write: bool) {
        if !write && AccessNoTouch::is_active() {
            return;
        }
        let mode = self.mode.load(Ordering::Acquire);
        if mode == 0 || mode == 3 && !write {
            return;
        }
        let previous = slot.load(Ordering::Relaxed);
        let now = self.seconds();
        if mode == 1 || mode == 3 {
            if previous >> 8 != now {
                slot.store((now << 8) | (previous & 255), Ordering::Relaxed);
            }
            return;
        }
        let draw = random();
        let factor = self.factor.load(Ordering::Relaxed);
        let _ = slot.try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
            let mut frequency = self.frequency(old);
            if frequency != 255 {
                let denominator = u64::from(frequency.saturating_sub(5)) * u64::from(factor) + 1;
                if draw.is_multiple_of(denominator) {
                    frequency += 1;
                }
            }
            Some((now << 8) | u32::from(frequency))
        });
    }
}
