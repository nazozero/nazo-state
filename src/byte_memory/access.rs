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
        if previous == 0 {
            (seconds() << 8) | 5
        } else {
            refreshed_word(previous)
        }
    }
    #[doc(hidden)]
    #[inline]
    pub fn sample_clock() -> u32 {
        live_seconds()
    }
    #[doc(hidden)]
    #[inline(always)]
    pub fn enter_clock(second: u32) -> impl Drop {
        ClockGuard::enter(second)
    }
    #[doc(hidden)]
    #[inline(always)]
    pub fn enter_live_clock() -> impl Drop {
        ClockGuard::enter(live_seconds())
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
    /// Enable constant-time admission checks while a memory limit is configured.
    /// Call outside transactions, like configure_access. Does not set a quota.
    fn track_memory_limit(&self, _enabled: bool) {}
    /// Read committed ownership. Without a limit this can visit shard counters.
    fn memory_allocated(&self) -> std::io::Result<usize> {
        Ok(self.memory_usage()?.allocated_bytes)
    }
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
impl super::ByteStore {
    pub(super) fn local_access(&self, word: u32) -> Option<AccessState> {
        (self.access_config().mode != AccessMode::Disabled).then(|| AccessState {
            word: AtomicU32::new(if word == 0 {
                self.access.initial()
            } else {
                word
            }),
            settings: self.access.clone(),
        })
    }
}
impl MemoryIntrospection for super::ByteStore {
    fn track_access(&self, word: u32) -> Option<Box<AccessState>> {
        self.local_access(word).map(Box::new)
    }
    fn access_config(&self) -> AccessConfig {
        self.access_config()
    }
    fn configure_access(&self, config: AccessConfig) -> std::io::Result<()> {
        self.configure_access(config)
    }
    fn track_memory_limit(&self, enabled: bool) {
        let _transition = self.access.transition.lock();
        self.totals.track_limit(&self.shards, enabled);
    }
    fn memory_allocated(&self) -> std::io::Result<usize> {
        Ok(self.totals.allocated(&self.shards))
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
const UNCACHED_SECOND: u32 = u32::MAX;

fn live_seconds() -> u32 {
    // Only access age is stored in whole seconds. TTL keeps its own clock.
    #[cfg(target_os = "linux")]
    let elapsed = {
        static ORIGIN: OnceLock<std::time::Duration> = OnceLock::new();
        let now = nazo_linux_io::monotonic_tick();
        now.saturating_sub(*ORIGIN.get_or_init(|| now))
    };
    #[cfg(not(target_os = "linux"))]
    let elapsed = {
        static ORIGIN: OnceLock<Instant> = OnceLock::new();
        ORIGIN.get_or_init(Instant::now).elapsed()
    };
    elapsed.as_secs() as u32 & 0x00ff_ffff
}

#[inline(always)]
fn seconds() -> u32 {
    let cached = CACHED_SECOND.get();
    if cached != UNCACHED_SECOND {
        cached
    } else {
        live_seconds()
    }
}

// Another connection may have already recorded a newer second. A cached
// match can skip a write, but only a fresh sample may replace a timestamp.
// Numeric ordering would break when the 24-bit clock wraps.
#[inline]
fn refreshed_word(old: u32) -> u32 {
    if CACHED_SECOND.get() == old >> 8 {
        old
    } else {
        (live_seconds() << 8) | (old & 255)
    }
}

pub(super) struct ClockGuard {
    previous: u32,
    _nosend: PhantomData<Rc<()>>,
}
impl ClockGuard {
    #[inline(always)]
    pub(super) fn enter(second: u32) -> Self {
        debug_assert!(second <= 0x00ff_ffff);
        Self {
            previous: CACHED_SECOND.replace(second),
            _nosend: PhantomData,
        }
    }
    #[inline(always)]
    pub(super) fn enter_if_uncached() -> Self {
        let current = CACHED_SECOND.get();
        if current != UNCACHED_SECOND {
            Self {
                previous: current,
                _nosend: PhantomData,
            }
        } else {
            Self::enter(live_seconds())
        }
    }
}
impl Drop for ClockGuard {
    #[inline(always)]
    fn drop(&mut self) {
        CACHED_SECOND.set(self.previous);
    }
}
// The age, decay and any replacement timestamp belong to a single observation.
fn summary_at(word: u32, now: u32, decay: u32) -> (u64, u8) {
    let idle = now.wrapping_sub(word >> 8) & 0x00ff_ffff;
    let periods = (idle / 60).checked_div(decay).unwrap_or(0);
    (
        u64::from(idle),
        (word as u8).saturating_sub(periods.min(255) as u8),
    )
}
impl KeyMemory {
    /// Inspect an uncommitted transaction image without acquiring another row lock.
    pub fn from_entry(_key: &[u8], row: crate::EntryRef<'_, [u8]>, config: AccessConfig) -> Self {
        let (idle_seconds, frequency) = if config.mode == AccessMode::Disabled {
            (0, 0)
        } else {
            let word = row.access.map_or(row.access_word, |access| access.word());
            summary_at(word, live_seconds(), config.lfu_decay_minutes)
        };
        Self {
            allocated_bytes: row.allocated_bytes,
            idle_seconds,
            frequency,
            no_evict: row.no_evict,
            expires_at: row.expires_at,
            value_type: crate::native::value_type(row.value).unwrap_or("string"),
            encoding: "staged",
        }
    }
}
thread_local! {
    static CAPTURE: Cell<u32> = const { Cell::new(0) };
    static NO_TOUCH: Cell<u32> = const { Cell::new(0) };
    static CLIENT_NO_TOUCH: Cell<bool> = const { Cell::new(false) };
    static RANDOM: Cell<u64> = const { Cell::new(0x9e3779b97f4a7c15) };
    static CACHED_SECOND: Cell<u32> = const { Cell::new(UNCACHED_SECOND) };
}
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
    pub(super) fn set(self, value: u32) {
        self.word.store(value, Ordering::Relaxed);
    }
    pub(super) fn reset(self) {
        self.set(self.settings.initial());
    }
    #[inline]
    pub(super) fn read_touch(self) {
        if CAPTURE.get() == 0 {
            self.settings.touch(self.word, false);
        }
    }
    #[inline]
    pub(super) fn on_overwrite(self) {
        if self.settings.mode.load(Ordering::Relaxed) == 2 {
            self.read_touch();
        } else {
            self.settings.touch(self.word, true);
        }
    }
    pub(super) fn summary(self) -> (u64, u8) {
        summary_at(
            self.word(),
            live_seconds(),
            self.settings.decay.load(Ordering::Relaxed),
        )
    }
    pub fn word(self) -> u32 {
        self.word.load(Ordering::Relaxed)
    }
    pub fn observe(self) -> u32 {
        self.settings.touch(self.word, false);
        self.word()
    }
    pub fn modified(self) {
        if self.settings.mode.load(Ordering::Relaxed) != 2 {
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
    pub(super) fn reset(&self) {
        self.word.store(self.settings.initial(), Ordering::Relaxed);
    }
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
    #[inline]
    pub(super) fn enabled(&self) -> bool {
        self.mode.load(Ordering::Relaxed) != 0
    }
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
    fn initial(&self) -> u32 {
        (seconds() << 8) | 5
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
    pub(super) fn buckets(&self) -> usize {
        self.words.len()
    }
    pub(super) fn word(&self, index: usize) -> u32 {
        self.words[index].load(Ordering::Relaxed)
    }
    pub(super) fn set(&self, index: usize, value: u32) {
        self.words[index].store(value, Ordering::Relaxed);
    }
    #[inline]
    pub(super) fn reset(&self, index: usize) {
        self.set(index, self.settings.initial());
    }
    #[inline]
    pub(super) fn is_lfu(&self) -> bool {
        self.settings.mode.load(Ordering::Relaxed) == 2
    }
    #[inline]
    pub(super) fn on_overwrite(&self, index: usize) {
        self.reference(index).on_overwrite();
    }
    #[inline]
    pub(super) fn modified(&self, index: usize) {
        self.reference(index).modified();
    }
    pub(super) fn reference(&self, index: usize) -> AccessRef<'_> {
        self.inline(&self.words[index])
    }
    pub(super) fn inline<'a>(&'a self, word: &'a AtomicU32) -> AccessRef<'a> {
        AccessRef {
            word,
            settings: &self.settings,
        }
    }
    pub(super) fn observe(&self, index: usize) {
        self.reference(index).read_touch();
    }
    pub(super) fn summary(&self, index: usize) -> (u64, u8) {
        self.reference(index).summary()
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
pub(super) fn insert<T>(
    rows: &mut HashTable<T>,
    access: &mut Option<Box<Access>>,
    hash: u64,
    row: T,
    hasher: impl Fn(&T) -> u64,
) -> usize {
    if let Some(access) = access {
        if rows.len() == rows.capacity() {
            rehash(rows, access, rows.len().saturating_mul(2).max(3), &hasher);
        }
        let index = rows.insert_unique(hash, row, &hasher).bucket_index();
        access.set(index, access.settings.initial());
        index
    } else {
        rows.insert_unique(hash, row, hasher).bucket_index()
    }
}
pub(super) fn shrink<T>(
    rows: &mut HashTable<T>,
    access: &mut Option<Box<Access>>,
    hasher: impl Fn(&T) -> u64,
) {
    if let Some(access) = access {
        rehash(rows, access, rows.len(), hasher);
    } else {
        rows.shrink_to_fit(hasher);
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
        if mode == 1 || mode == 3 {
            // Multiple live readers can touch the same record. A delayed
            // reader must not overwrite a newer second, including at wrap.
            let _ = slot.try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
                let new = refreshed_word(old);
                (new != old).then_some(new)
            });
            return;
        }
        let draw = random();
        let factor = self.factor.load(Ordering::Relaxed);
        let _ = slot.try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
            // Sample after loading the observed word, including on retries.
            let now = live_seconds();
            let (_, mut frequency) = summary_at(old, now, self.decay.load(Ordering::Relaxed));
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

#[test]
fn idle_and_decay_use_the_same_24_bit_clock() {
    let initial = ((0x00ff_ffff - 59) << 8) | 5;
    assert_eq!(summary_at(initial, 0x00ff_ffff, 1), (59, 5));
    assert_eq!(summary_at(initial, 0, 1), (60, 4));
    assert_eq!(summary_at(initial, 0, 2), (60, 5));
    assert_eq!(summary_at(initial, 0, 0), (60, 5));
    assert_eq!(summary_at(initial, 240, 1), (300, 0));
}

#[cfg(test)]
mod v6_access_tests {
    use super::*;
    use crate::ByteStore;
    use std::time::Duration;

    fn set_lfu(db: &ByteStore) {
        db.configure_access(AccessConfig {
            mode: AccessMode::Lfu,
            lfu_log_factor: 0,
            lfu_decay_minutes: 1,
        })
        .unwrap();
    }

    fn set_lru(db: &ByteStore) {
        db.configure_access(AccessConfig {
            mode: AccessMode::Lru,
            lfu_log_factor: 10,
            lfu_decay_minutes: 1,
        })
        .unwrap();
    }

    #[test]
    fn wide_access_follows_the_key_through_growth_shrink_and_reenable() {
        let db = ByteStore::new(1);
        set_lfu(&db);
        let key = &0u128.to_be_bytes();
        db.put(key, &[7; 64], None).unwrap();
        for _ in 0..8 {
            db.read(key, |v| assert!(v.is_some()));
        }
        let freq = db.key_memory(key).unwrap().frequency;
        for i in 1u128..2048 {
            db.put(&i.to_be_bytes(), &[9; 64], None).unwrap();
        }
        assert_eq!(db.key_memory(key).unwrap().frequency, freq);
        for i in 1u128..2048 {
            assert!(db.delete(&i.to_be_bytes()).unwrap());
        }
        db.shrink_to_fit();
        assert_eq!(db.key_memory(key).unwrap().frequency, freq);
        db.configure_access(AccessConfig::default()).unwrap();
        set_lfu(&db);
        assert_eq!(db.key_memory(key).unwrap().frequency, 5);
    }

    #[test]
    fn stale_scope_cannot_rewind_a_newer_access_word() {
        let settings = Settings::default();
        let now = live_seconds();
        let stale = now.wrapping_sub(1) & 0x00ff_ffff;
        let _scope = ClockGuard::enter(stale);
        let old = (now << 8) | 6;
        assert_ne!(AccessConfig::modified_word(old) >> 8, stale);
        for mode in [AccessMode::Lru, AccessMode::Lrm, AccessMode::Lfu] {
            settings.set(AccessConfig {
                mode,
                lfu_log_factor: 0,
                lfu_decay_minutes: 1,
            });
            let slot = AtomicU32::new(old);
            settings.touch(&slot, mode == AccessMode::Lrm);
            let word = slot.load(Ordering::Relaxed);
            assert_ne!(word >> 8, stale);
            assert_eq!(word as u8, if mode == AccessMode::Lfu { 7 } else { 6 });
        }
    }

    #[test]
    fn clock_guard_restores_on_nested_drop_and_panic() {
        assert_eq!(CACHED_SECOND.get(), UNCACHED_SECOND);
        {
            let _outer = AccessConfig::enter_clock(123);
            assert_eq!(seconds(), 123);
            let panicked = std::panic::catch_unwind(|| {
                let _inner = AccessConfig::enter_clock(456);
                assert_eq!(seconds(), 456);
                panic!("unwind");
            });
            assert!(panicked.is_err());
            assert_eq!(seconds(), 123);
        }
        assert_eq!(CACHED_SECOND.get(), UNCACHED_SECOND);
    }

    #[test]
    fn in_place_overwrite_preserves_lfu_on_live_and_resets_on_expired() {
        let db = ByteStore::new(4);
        set_lfu(&db);
        // Test short (compact), heap (> compact), and long key (> SHORT_KEY)
        let long_key = vec![b'k'; 200];
        let cases: &[(&[u8], Vec<u8>, Vec<u8>)] = &[
            (b"short", vec![b'a'; 32], vec![b'b'; 32]),
            (b"short_resize", vec![b'a'; 16], vec![b'b'; 48]),
            (b"short_to_heap", vec![b'a'; 16], vec![b'b'; 4096]),
            (b"heap", vec![b'c'; 4096], vec![b'd'; 4096]),
            (b"heap_resize", vec![b'c'; 4096], vec![b'd'; 2048]),
            (&long_key, vec![b'e'; 64], vec![b'f'; 64]),
        ];
        for (key, v1, v2) in cases {
            db.put(key, v1, None).unwrap();
            // Bump LFU frequency well above initial 5 (factor = 0 => every read increments)
            for _ in 0..8 {
                assert!(db.read(key, |v| v == Some(v1.as_slice())));
            }
            let before = db.key_memory(key).unwrap();
            assert!(
                before.frequency >= 12,
                "key={key:?} freq={}",
                before.frequency
            );

            // Live overwrite must observe LFU (incrementing frequency unless NO_TOUCH)
            // and never reset frequency back to 5.
            db.put(key, v2, None).unwrap();
            let after = db.key_memory(key).unwrap();
            assert_eq!(
                after.frequency,
                before.frequency.saturating_add(1),
                "live overwrite must observe LFU freq for {key:?}"
            );
            {
                let _nt = AccessNoTouch::enter();
                db.put(key, v2, None).unwrap();
            }
            let after_nt = db.key_memory(key).unwrap();
            assert_eq!(
                after_nt.frequency, after.frequency,
                "NO_TOUCH live overwrite must preserve LFU freq for {key:?}"
            );
            assert!(db.read(key, |v| v == Some(v2.as_slice())));
        }

        // Expired key overwrite must reset LFU frequency back to 5 (across short, heap, long)
        let past = Instant::now() - Duration::from_secs(1);
        for (key, v1, v2) in [
            (b"exp_short".as_slice(), vec![b'a'; 32], vec![b'b'; 32]),
            (b"exp_heap".as_slice(), vec![b'c'; 4096], vec![b'd'; 4096]),
            (&long_key[..], vec![b'e'; 64], vec![b'f'; 64]),
        ] {
            db.put(key, &v1, Some(Instant::now() + Duration::from_secs(60)))
                .unwrap();
            for _ in 0..8 {
                assert!(db.read(key, |v| v.is_some()));
            }
            let boosted = db.key_memory(key).unwrap().frequency;
            assert!(boosted >= 12);
            // Force expiry via update_expiration
            let _ = db.try_update_expiration(key, |_| Ok::<_, ()>((Some(past), ())));
            db.put(key, &v2, None).unwrap();
            let reset = db.key_memory(key).unwrap();
            assert_eq!(
                reset.frequency, 5,
                "expired overwrite must reset LFU freq to 5 for {key:?}"
            );
        }
    }

    #[test]
    fn no_touch_and_cached_clock_respect_introspection_and_policy_switch() {
        let db = ByteStore::new(4);
        set_lru(&db);
        // Simulate a key written 10 seconds in the past using scoped clock
        let live_now = AccessConfig::sample_clock();
        let ten_ago = live_now.wrapping_sub(10) & 0x00ff_ffff;
        {
            let _g = AccessConfig::enter_clock(ten_ago);
            db.put(b"k1", b"val1", None).unwrap();
            db.put(b"k2", &[b'h'; 4096], None).unwrap();
            // Even while cached clock is active, key_memory uses live_seconds()
            let km = db.key_memory(b"k1").unwrap();
            assert!(km.idle_seconds >= 10 && km.idle_seconds <= 12);
        }

        // NO_TOUCH suppresses read observation (both global enter and client scope)
        {
            let _nt = AccessNoTouch::enter();
            assert!(db.read(b"k1", |v| v == Some(b"val1".as_slice())));
        }
        assert!(db.key_memory(b"k1").unwrap().idle_seconds >= 10);
        {
            let _cnt = AccessNoTouch::client(true);
            assert!(db.read(b"k2", |v| v.is_some()));
        }
        assert!(db.key_memory(b"k2").unwrap().idle_seconds >= 10);

        // Normal read updates LRU timestamp to live_now
        assert!(db.read(b"k1", |v| v == Some(b"val1".as_slice())));
        assert!(db.key_memory(b"k1").unwrap().idle_seconds <= 1);

        // Live in-place overwrite updates LRU timestamp even with cached live clock
        {
            let _g = AccessConfig::enter_live_clock();
            db.put(b"k2", &[b'z'; 4096], None).unwrap();
        }
        assert!(db.key_memory(b"k2").unwrap().idle_seconds <= 1);

        // Dynamic policy switch to LRM: read does NOT update timestamp, write DOES
        db.configure_access(AccessConfig {
            mode: AccessMode::Lrm,
            lfu_log_factor: 10,
            lfu_decay_minutes: 1,
        })
        .unwrap();
        {
            let _g = AccessConfig::enter_clock(ten_ago);
            db.put(b"lrm", b"old", None).unwrap();
        }
        assert!(db.read(b"lrm", |v| v == Some(b"old".as_slice())));
        assert!(db.key_memory(b"lrm").unwrap().idle_seconds >= 10);
        db.put(b"lrm", b"new", None).unwrap();
        assert!(db.key_memory(b"lrm").unwrap().idle_seconds <= 1);

        // Dynamic switch to Disabled and back to LRU
        db.configure_access(AccessConfig::default()).unwrap();
        assert_eq!(db.key_memory(b"lrm").unwrap().idle_seconds, 0);
        set_lru(&db);
        assert!(db.key_memory(b"lrm").unwrap().idle_seconds <= 1);

        // DELETE & re-insert via update_borrowed (SET NX pattern) initializes fresh access word
        assert!(db.delete(b"k1").unwrap());
        assert!(db.key_memory(b"k1").is_none());
        db.update_borrowed(b"k1", |_| (crate::Change::set(b"nxval".as_slice()), ()))
            .unwrap();
        let km_nx = db.key_memory(b"k1").unwrap();
        assert_eq!(km_nx.frequency, 5);
        assert!(km_nx.idle_seconds <= 1);
    }

    #[test]
    fn read_many_all_touches_all_keys_with_single_clock() {
        let db = ByteStore::new(4);
        set_lru(&db);
        let live_now = AccessConfig::sample_clock();
        let ten_ago = live_now.wrapping_sub(10) & 0x00ff_ffff;
        {
            let _g = AccessConfig::enter_clock(ten_ago);
            db.put(b"m1", b"v1", None).unwrap();
            db.put(b"m2", b"v2", None).unwrap();
            db.put(b"m3", b"v3", None).unwrap();
            db.put(b"m4", b"v4", None).unwrap();
        }
        let keys: [&[u8]; 4] = [b"m1", b"m2", b"m3", b"m4"];
        let hits = db
            .read_many_all(&keys, |rows| rows.iter().filter(|r| r.is_some()).count())
            .unwrap();
        assert_eq!(hits, 4);
        for k in keys {
            assert!(db.key_memory(k).unwrap().idle_seconds <= 1);
        }
        // Standalone read_many_all must leave thread clock uncached
        assert_eq!(CACHED_SECOND.get(), UNCACHED_SECOND);
    }
}
