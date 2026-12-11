//! Research-only global allocator ledger. Never linked into production builds.
//! System receives the original layouts; static metadata is instrument overhead.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::{Cell, UnsafeCell},
    sync::atomic::{AtomicBool, Ordering},
};

const CAPACITY: usize = 1 << 17;
const EVENT_CAPACITY: usize = 1 << 15;
const TRACE_FULL: u64 = 128;
const OVERFLOW: u64 = 1;
const UNDERFLOW: u64 = 2;
const TABLE_FULL: u64 = 4;
const DUPLICATE: u64 = 8;
const UNKNOWN_FREE: u64 = 16;
const WRONG_LAYOUT: u64 = 32;
const UNKNOWN_REALLOC: u64 = 64;

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub(super) struct Snapshot {
    pub epoch: u64,
    pub raw_events: usize,
    pub start_total_live: usize,
    pub total_live: usize,
    pub peak_total_live: usize,
    pub alloc_calls: usize,
    pub zeroed_calls: usize,
    pub realloc_calls: usize,
    pub dealloc_calls: usize,
    pub requested_alloc_bytes: usize,
    pub requested_realloc_bytes: usize,
    pub successful_alloc_bytes: usize,
    pub freed_bytes: usize,
    pub failed_allocs: usize,
    pub failed_reallocs: usize,
    pub new_live_bytes: usize,
    pub new_peak_bytes: usize,
    pub product_new_live_bytes: usize,
    pub product_new_peak_bytes: usize,
    pub preexisting_freed_bytes: usize,
    pub preexisting_realloc_growth: usize,
    pub preexisting_realloc_shrink: usize,
    pub observer_alloc_calls: usize,
    pub observer_requested_bytes: usize,
    pub live_slots: usize,
    pub peak_live_slots: usize,
    pub errors: u64,
}
impl Snapshot {
    const ZERO: Self = Self {
        epoch: 0,
        raw_events: 0,
        start_total_live: 0,
        total_live: 0,
        peak_total_live: 0,
        alloc_calls: 0,
        zeroed_calls: 0,
        realloc_calls: 0,
        dealloc_calls: 0,
        requested_alloc_bytes: 0,
        requested_realloc_bytes: 0,
        successful_alloc_bytes: 0,
        freed_bytes: 0,
        failed_allocs: 0,
        failed_reallocs: 0,
        new_live_bytes: 0,
        new_peak_bytes: 0,
        product_new_live_bytes: 0,
        product_new_peak_bytes: 0,
        preexisting_freed_bytes: 0,
        preexisting_realloc_growth: 0,
        preexisting_realloc_shrink: 0,
        observer_alloc_calls: 0,
        observer_requested_bytes: 0,
        live_slots: 0,
        peak_live_slots: 0,
        errors: 0,
    };
}
#[derive(Clone, Copy, serde::Serialize)]
struct Slot {
    pointer: usize,
    size: usize,
    align: usize,
    epoch: u64,
    observer: bool,
    state: u8, // 0 never used, 1 occupied, 2 tombstone
}
impl Slot {
    const EMPTY: Self = Self {
        pointer: 0,
        size: 0,
        align: 0,
        epoch: 0,
        observer: false,
        state: 0,
    };
}
#[derive(Clone, Copy, serde::Serialize)]
struct Event {
    operation: u8, // 1 alloc, 2 alloc_zeroed, 3 dealloc, 4 realloc
    pointer: usize,
    result: usize,
    size: usize,
    requested: usize,
    align: usize,
    observer: bool,
}
#[derive(serde::Serialize)]
pub(super) struct Trace {
    baseline: Vec<Slot>,
    events: Vec<Event>,
}
enum Location {
    Found(usize),
    Vacant(usize),
    Full,
}
struct Ledger<const N: usize> {
    slots: [Slot; N],
    total_live: usize,
    used: usize,
    errors: u64,
    active: bool,
    started: bool,
    window: Snapshot,
    trace: Option<Trace>,
}
fn add(a: usize, b: usize, errors: &mut u64) -> usize {
    match a.checked_add(b) {
        Some(v) => v,
        None => {
            *errors |= OVERFLOW;
            usize::MAX
        }
    }
}
fn sub(a: usize, b: usize, errors: &mut u64) -> usize {
    match a.checked_sub(b) {
        Some(v) => v,
        None => {
            *errors |= UNDERFLOW;
            0
        }
    }
}
impl<const N: usize> Ledger<N> {
    const fn new() -> Self {
        assert!(N > 0 && N.is_power_of_two());
        Self {
            slots: [Slot::EMPTY; N],
            total_live: 0,
            used: 0,
            errors: 0,
            active: false,
            started: false,
            window: Snapshot::ZERO,
            trace: None,
        }
    }
    fn event(&mut self, event: Event) {
        if self.active {
            if let Some(trace) = &mut self.trace {
                if trace.events.len() < trace.events.capacity() {
                    // The capacity was allocated before entering the epoch.
                    trace.events.push(event);
                } else {
                    self.errors |= TRACE_FULL;
                }
            }
        }
    }
    fn locate(&self, pointer: usize) -> Location {
        let mixed = pointer.wrapping_mul(0x9e3779b97f4a7c15_u64 as usize) ^ (pointer >> 17);
        let start = mixed & (N - 1);
        let mut vacant = None;
        for n in 0..N {
            let index = start.wrapping_add(n) & (N - 1);
            let slot = self.slots[index];
            match slot.state {
                0 => return Location::Vacant(vacant.unwrap_or(index)),
                1 if slot.pointer == pointer => return Location::Found(index),
                2 if vacant.is_none() => vacant = Some(index),
                _ => {}
            }
        }
        vacant.map_or(Location::Full, Location::Vacant)
    }
    fn insert(&mut self, slot: Slot) {
        match self.locate(slot.pointer) {
            Location::Vacant(index) => {
                self.slots[index] = slot;
                self.used = add(self.used, 1, &mut self.errors);
            }
            Location::Found(_) => self.errors |= DUPLICATE,
            Location::Full => self.errors |= TABLE_FULL,
        }
    }
    fn remove(&mut self, pointer: usize, size: usize, align: usize, error: u64) -> Option<Slot> {
        if let Location::Found(index) = self.locate(pointer) {
            let value = self.slots[index];
            if value.size != size || value.align != align {
                self.errors |= WRONG_LAYOUT;
            }
            self.slots[index].state = 2;
            self.used = sub(self.used, 1, &mut self.errors);
            Some(value)
        } else {
            self.errors |= error;
            None
        }
    }
    fn peaks(&mut self) {
        if self.active {
            self.window.peak_total_live = self.window.peak_total_live.max(self.total_live);
            self.window.new_peak_bytes = self.window.new_peak_bytes.max(self.window.new_live_bytes);
            self.window.product_new_peak_bytes = self
                .window
                .product_new_peak_bytes
                .max(self.window.product_new_live_bytes);
            self.window.peak_live_slots = self.window.peak_live_slots.max(self.used);
        }
    }
    fn begin(&mut self) -> Option<Snapshot> {
        if self.started || self.errors != 0 {
            return None;
        }
        self.started = true;
        self.active = true;
        self.window = Snapshot {
            epoch: 1,
            start_total_live: self.total_live,
            total_live: self.total_live,
            peak_total_live: self.total_live,
            live_slots: self.used,
            peak_live_slots: self.used,
            ..Snapshot::ZERO
        };
        Some(self.snapshot())
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            total_live: self.total_live,
            live_slots: self.used,
            raw_events: self.trace.as_ref().map_or(0, |trace| trace.events.len()),
            errors: self.errors,
            ..self.window
        }
    }
    fn finish(&mut self) -> Option<Snapshot> {
        if !self.active {
            return None;
        }
        let snapshot = self.snapshot();
        self.active = false;
        Some(snapshot)
    }
    fn allocated(
        &mut self,
        pointer: usize,
        size: usize,
        align: usize,
        observer: bool,
        zeroed: bool,
    ) {
        self.event(Event {
            operation: if zeroed { 2 } else { 1 },
            pointer: 0,
            result: pointer,
            size,
            requested: size,
            align,
            observer,
        });
        if self.active {
            self.window.alloc_calls = add(self.window.alloc_calls, 1, &mut self.errors);
            self.window.zeroed_calls = add(
                self.window.zeroed_calls,
                usize::from(zeroed),
                &mut self.errors,
            );
            self.window.requested_alloc_bytes =
                add(self.window.requested_alloc_bytes, size, &mut self.errors);
            if observer {
                self.window.observer_alloc_calls =
                    add(self.window.observer_alloc_calls, 1, &mut self.errors);
                self.window.observer_requested_bytes =
                    add(self.window.observer_requested_bytes, size, &mut self.errors);
            }
        }
        if pointer == 0 {
            if self.active {
                self.window.failed_allocs = add(self.window.failed_allocs, 1, &mut self.errors);
            }
            return;
        }
        self.total_live = add(self.total_live, size, &mut self.errors);
        let epoch = if self.active { self.window.epoch } else { 0 };
        if self.active {
            self.window.successful_alloc_bytes =
                add(self.window.successful_alloc_bytes, size, &mut self.errors);
            self.window.new_live_bytes = add(self.window.new_live_bytes, size, &mut self.errors);
            if !observer {
                self.window.product_new_live_bytes =
                    add(self.window.product_new_live_bytes, size, &mut self.errors);
            }
        }
        self.insert(Slot {
            pointer,
            size,
            align,
            epoch,
            observer,
            state: 1,
        });
        self.peaks();
    }
    fn deallocated(&mut self, pointer: usize, size: usize, align: usize) {
        self.event(Event {
            operation: 3,
            pointer,
            result: 0,
            size,
            requested: 0,
            align,
            observer: observing(),
        });
        let slot = self.remove(pointer, size, align, UNKNOWN_FREE);
        self.total_live = sub(self.total_live, size, &mut self.errors);
        if self.active {
            self.window.dealloc_calls = add(self.window.dealloc_calls, 1, &mut self.errors);
            self.window.freed_bytes = add(self.window.freed_bytes, size, &mut self.errors);
            if let Some(slot) = slot {
                if slot.epoch == self.window.epoch {
                    self.window.new_live_bytes =
                        sub(self.window.new_live_bytes, slot.size, &mut self.errors);
                    if !slot.observer {
                        self.window.product_new_live_bytes = sub(
                            self.window.product_new_live_bytes,
                            slot.size,
                            &mut self.errors,
                        );
                    }
                } else {
                    self.window.preexisting_freed_bytes = add(
                        self.window.preexisting_freed_bytes,
                        slot.size,
                        &mut self.errors,
                    );
                }
            }
        }
    }
    fn reallocated(
        &mut self,
        old: usize,
        size: usize,
        align: usize,
        requested: usize,
        pointer: usize,
        observer: bool,
    ) {
        self.event(Event {
            operation: 4,
            pointer: old,
            result: pointer,
            size,
            requested,
            align,
            observer,
        });
        if self.active {
            self.window.realloc_calls = add(self.window.realloc_calls, 1, &mut self.errors);
            self.window.requested_realloc_bytes = add(
                self.window.requested_realloc_bytes,
                requested,
                &mut self.errors,
            );
            if observer {
                self.window.observer_requested_bytes = add(
                    self.window.observer_requested_bytes,
                    requested,
                    &mut self.errors,
                );
            }
        }
        if pointer == 0 {
            if self.active {
                self.window.failed_reallocs = add(self.window.failed_reallocs, 1, &mut self.errors);
            }
            return;
        }
        let original = self.remove(old, size, align, UNKNOWN_REALLOC);
        self.total_live = sub(self.total_live, size, &mut self.errors);
        self.total_live = add(self.total_live, requested, &mut self.errors);
        if let Some(mut slot) = original {
            if self.active {
                if slot.epoch == self.window.epoch {
                    self.window.new_live_bytes =
                        sub(self.window.new_live_bytes, size, &mut self.errors);
                    self.window.new_live_bytes =
                        add(self.window.new_live_bytes, requested, &mut self.errors);
                    if !slot.observer {
                        self.window.product_new_live_bytes =
                            sub(self.window.product_new_live_bytes, size, &mut self.errors);
                        self.window.product_new_live_bytes = add(
                            self.window.product_new_live_bytes,
                            requested,
                            &mut self.errors,
                        );
                    }
                } else if requested >= size {
                    self.window.preexisting_realloc_growth = add(
                        self.window.preexisting_realloc_growth,
                        requested - size,
                        &mut self.errors,
                    );
                } else {
                    self.window.preexisting_realloc_shrink = add(
                        self.window.preexisting_realloc_shrink,
                        size - requested,
                        &mut self.errors,
                    );
                }
            }
            slot.pointer = pointer;
            slot.size = requested;
            self.insert(slot);
        }
        self.peaks();
    }
}

struct Shared(UnsafeCell<Ledger<CAPACITY>>);
// SAFETY: all access to the UnsafeCell is serialized by LOCK. Metadata updates
// do not call Rust allocation, formatting or user callbacks. The realloc path
// below deliberately calls System directly while holding this serialization.
unsafe impl Sync for Shared {}
static LEDGER: Shared = Shared(UnsafeCell::new(Ledger::new()));
static LOCK: AtomicBool = AtomicBool::new(false);
fn locked<R>(run: impl FnOnce(&mut Ledger<CAPACITY>) -> R) -> R {
    while LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        std::hint::spin_loop();
    }
    struct Unlock;
    impl Drop for Unlock {
        fn drop(&mut self) {
            LOCK.store(false, Ordering::Release);
        }
    }
    let guard = Unlock;
    // SAFETY: this call holds the sole ledger lock until guard drops.
    let result = run(unsafe { &mut *LEDGER.0.get() });
    drop(guard);
    result
}
thread_local! { static OBSERVER: Cell<bool> = const { Cell::new(false) }; }
pub(super) struct Observer(bool);
impl Observer {
    pub(super) fn enter() -> Self {
        Self(OBSERVER.replace(true))
    }
}
impl Drop for Observer {
    fn drop(&mut self) {
        OBSERVER.set(self.0);
    }
}
fn observing() -> bool {
    OBSERVER.try_with(Cell::get).unwrap_or(false)
}
pub(super) fn begin() -> Option<Snapshot> {
    let used = locked(|ledger| {
        if ledger.started || ledger.errors != 0 {
            None
        } else {
            Some(ledger.used)
        }
    })?;
    // Allocate recording storage outside the metadata lock and before the epoch.
    // These buffers are themselves part of the captured preexisting inventory.
    let mut trace = Trace {
        baseline: Vec::with_capacity(used.saturating_add(256).min(CAPACITY)),
        events: Vec::with_capacity(EVENT_CAPACITY),
    };
    let result = locked(move |ledger| {
        if ledger.started || ledger.errors != 0 || ledger.used > trace.baseline.capacity() {
            return Err(trace); // Ownership leaves the lock before cleanup can allocate/free.
        }
        for slot in &ledger.slots {
            if slot.state == 1 {
                trace.baseline.push(*slot);
            }
        }
        let start = ledger.begin();
        ledger.trace = Some(trace);
        Ok(start)
    });
    match result {
        Ok(start) => start,
        Err(trace) => {
            drop(trace);
            None
        }
    }
}
pub(super) fn snapshot() -> Snapshot {
    locked(|ledger| ledger.snapshot())
}
pub(super) fn finish() -> Option<Snapshot> {
    locked(Ledger::finish)
}
#[derive(serde::Serialize)]
pub(super) struct InstrumentationStorage {
    ledger_static_bytes: usize,
    lock_static_bytes: usize,
    observer_tls_payload_bytes_per_initialized_thread: usize,
    ledger_slot_capacity: usize,
    ledger_slot_bytes: usize,
    trace_event_capacity: usize,
    trace_event_bytes: usize,
    trace_heap_capacity_bytes: usize,
    initial_snapshot_capacity: usize,
    initial_snapshot_slot_bytes: usize,
    initial_snapshot_heap_capacity_bytes: usize,
    trace_buffer_pointer: usize,
    initial_snapshot_buffer_pointer: usize,
}
pub(super) fn instrumentation_storage() -> InstrumentationStorage {
    locked(|ledger| {
        let (trace_capacity, baseline_capacity, trace_pointer, baseline_pointer) =
            ledger.trace.as_ref().map_or((0, 0, 0, 0), |trace| {
                (
                    trace.events.capacity(),
                    trace.baseline.capacity(),
                    trace.events.as_ptr() as usize,
                    trace.baseline.as_ptr() as usize,
                )
            });
        InstrumentationStorage {
            ledger_static_bytes: std::mem::size_of::<Ledger<CAPACITY>>(),
            lock_static_bytes: std::mem::size_of::<AtomicBool>(),
            observer_tls_payload_bytes_per_initialized_thread: std::mem::size_of::<Cell<bool>>(),
            ledger_slot_capacity: CAPACITY,
            ledger_slot_bytes: std::mem::size_of::<Slot>(),
            trace_event_capacity: trace_capacity,
            trace_event_bytes: std::mem::size_of::<Event>(),
            trace_heap_capacity_bytes: trace_capacity * std::mem::size_of::<Event>(),
            initial_snapshot_capacity: baseline_capacity,
            initial_snapshot_slot_bytes: std::mem::size_of::<Slot>(),
            initial_snapshot_heap_capacity_bytes: baseline_capacity * std::mem::size_of::<Slot>(),
            trace_buffer_pointer: trace_pointer,
            initial_snapshot_buffer_pointer: baseline_pointer,
        }
    })
}
pub(super) fn take_trace() -> Option<Trace> {
    locked(|ledger| {
        if ledger.active {
            None
        } else {
            ledger.trace.take()
        }
    })
}
pub(super) fn capacity() -> usize {
    CAPACITY
}

// SAFETY: the caller supplies exactly the original GlobalAlloc contract. This
// layer forwards System's original pointer/layout/result unchanged.
pub(super) unsafe fn system_alloc(layout: Layout, zeroed: bool) -> *mut u8 {
    let pointer = if zeroed {
        unsafe { System.alloc_zeroed(layout) }
    } else {
        unsafe { System.alloc(layout) }
    };
    let observer = observing();
    locked(|ledger| {
        ledger.allocated(
            pointer as usize,
            layout.size(),
            layout.align(),
            observer,
            zeroed,
        )
    });
    pointer
}
pub(super) unsafe fn system_dealloc(pointer: *mut u8, layout: Layout) {
    locked(|ledger| ledger.deallocated(pointer as usize, layout.size(), layout.align()));
    unsafe { System.dealloc(pointer, layout) };
}
pub(super) unsafe fn system_realloc(pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
    let observer = observing();
    // Hold metadata serialization across realloc: another thread can reuse its
    // freed old address before realloc returns. Its record must wait until the
    // old pointer has been removed. System is not this Rust global allocator.
    locked(|ledger| {
        let result = unsafe { System.realloc(pointer, layout, size) };
        ledger.reallocated(
            pointer as usize,
            layout.size(),
            layout.align(),
            size,
            result as usize,
            observer,
        );
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_trace_includes_failed_requests_zeroing_and_snapshot_boundaries() {
        let mut x = Ledger::<8>::new();
        x.trace = Some(Trace {
            baseline: Vec::with_capacity(8),
            events: Vec::with_capacity(8),
        });
        x.begin().unwrap();
        x.allocated(0, 128, 8, false, false);
        x.allocated(0x1000, 64, 8, true, true);
        x.reallocated(0x1000, 64, 8, 256, 0, false);
        assert_eq!(x.snapshot().raw_events, 3);
        x.deallocated(0x1000, 64, 8);
        let events = &x.trace.as_ref().unwrap().events;
        assert_eq!(events.len(), 4);
        assert_eq!(events[0].result, 0);
        assert_eq!(events[1].operation, 2);
        assert_eq!(events[2].operation, 4);
        assert_eq!(events[2].result, 0);
        assert_eq!(events[3].operation, 3);
        assert_eq!(x.errors, 0);
    }
    #[test]
    fn raw_trace_capacity_exhaustion_is_a_visible_failed_prefix() {
        let mut x = Ledger::<8>::new();
        x.trace = Some(Trace {
            baseline: Vec::with_capacity(8),
            events: Vec::with_capacity(1),
        });
        x.begin().unwrap();
        x.allocated(0x1000, 8, 8, false, false);
        x.allocated(0x2000, 8, 8, false, false);
        assert_eq!(x.snapshot().raw_events, 1);
        assert_eq!(x.snapshot().alloc_calls, 2);
        assert_ne!(x.snapshot().errors & TRACE_FULL, 0);
    }
    #[test]
    fn a_preexisting_free_does_not_hide_a_new_live_object() {
        let mut x = Ledger::<8>::new();
        x.allocated(0x1000, 1024, 8, false, false);
        x.begin().unwrap();
        x.deallocated(0x1000, 1024, 8);
        x.allocated(0x2000, 1024, 8, false, false);
        let s = x.snapshot();
        assert_eq!(s.total_live, s.start_total_live);
        assert_eq!(s.new_live_bytes, 1024);
        assert_eq!(s.product_new_live_bytes, 1024);
        assert_eq!(s.preexisting_freed_bytes, 1024);
        assert_eq!(s.errors, 0);
    }
    #[test]
    fn resize_preserves_origin_and_failed_resize_preserves_the_old_object() {
        let mut x = Ledger::<8>::new();
        x.allocated(0x1000, 64, 8, false, false);
        x.begin().unwrap();
        x.reallocated(0x1000, 64, 8, 256, 0, false);
        assert_eq!(x.snapshot().total_live, 64);
        x.reallocated(0x1000, 64, 8, 128, 0x2000, false);
        x.reallocated(0x2000, 128, 8, 32, 0x2000, false);
        let s = x.snapshot();
        assert_eq!(s.preexisting_realloc_growth, 64);
        assert_eq!(s.preexisting_realloc_shrink, 96);
        assert_eq!(s.new_live_bytes, 0);
        assert_eq!(s.total_live, 32);
        assert_eq!(s.failed_reallocs, 1);
        x.deallocated(0x2000, 32, 8);
        assert_eq!(x.snapshot().total_live, 0);
        assert_eq!(x.errors, 0);
    }
    #[test]
    fn freeing_on_another_observer_scope_keeps_birth_classification() {
        let mut x = Ledger::<8>::new();
        x.begin().unwrap();
        x.allocated(0x1000, 32, 8, true, false);
        x.allocated(0x2000, 48, 8, false, false);
        x.deallocated(0x1000, 32, 8);
        assert_eq!(x.snapshot().product_new_live_bytes, 48);
        x.reallocated(0x2000, 48, 8, 64, 0x3000, true);
        assert_eq!(x.snapshot().product_new_live_bytes, 64);
        x.deallocated(0x3000, 64, 8);
        assert_eq!(x.snapshot().product_new_live_bytes, 0);
        assert_eq!(x.errors, 0);
    }
    #[test]
    fn capacity_and_unknown_pointer_failures_are_visible_and_tombstones_reusable() {
        let mut x = Ledger::<2>::new();
        x.begin().unwrap();
        x.allocated(0x1000, 8, 8, false, false);
        x.allocated(0x2000, 8, 8, false, false);
        x.deallocated(0x1000, 8, 8);
        x.allocated(0x3000, 8, 8, false, false);
        assert_eq!(x.errors, 0);
        x.allocated(0x4000, 8, 8, false, false);
        assert_ne!(x.errors & TABLE_FULL, 0);
        x.deallocated(0x5000, 8, 8);
        assert_ne!(x.errors & UNKNOWN_FREE, 0);
    }
}
