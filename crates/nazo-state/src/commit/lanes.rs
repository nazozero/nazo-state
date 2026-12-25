//! Per-producer WAL mailboxes. Only the journal owner consumes the lanes,
//! under State. A ticket is issued inside the shard guard, after securing
//! both capacity and a slot. Never allocate or call user code between
//! issuance and publication.
use super::{AtomicU64, AtomicUsize, Committer, Ordering, Payload, State, io};
use rtrb::{Producer, RingBuffer};
use std::cell::RefCell;

// The last slot links a full page to its successor. The producer
// never takes State again on rollover. Every page except the tail
// is backed by charged frames and is dropped as soon as it drains.
const SLOTS: usize = 256;
// Covers one large document or hot small-frame reuse pool per producer.
// Independent of forward admission; recycling never delays acknowledgement.
const RECYCLE_BYTES: usize = 2 * 1024 * 1024;
const POOL_CAP: usize = 128;
const LEASE_BYTES: usize = 64 * 1024;
const MAX_INGRESS_BYTES: usize = 64 * 1024 * 1024;
struct Lane(rtrb::Consumer<Slot>);
pub(super) struct Mailbox {
    incoming: Lane,
    recycle: Producer<Vec<u8>>,
    retained: std::sync::Arc<AtomicUsize>,
}

#[derive(Default)]
pub(super) struct IngressBudget {
    pub(super) bytes: AlignedUsize,
    pub(super) lease_holders: AlignedUsize,
}

struct Sender {
    outgoing: Producer<Slot>,
    returned: rtrb::Consumer<Vec<u8>>,
    retained: std::sync::Arc<AtomicUsize>,
    budget: std::sync::Arc<IngressBudget>,
    credit: usize,
}

impl Drop for Sender {
    fn drop(&mut self) {
        if self.credit != 0 {
            self.budget.lease_holders.fetch_sub(1, Ordering::Relaxed);
            self.budget.bytes.fetch_sub(self.credit, Ordering::Relaxed);
            self.credit = 0;
        }
    }
}

impl Mailbox {
    pub(super) fn give_back(&mut self, bytes: &mut Vec<u8>) {
        // A disconnected producer or a saturated return path must never
        // block the WAL owner. The reverse queue cannot grow.
        let n = bytes.capacity();
        if self.recycle.is_abandoned()
            || self.recycle.is_full()
            || self.retained.load(Ordering::Relaxed) + n > RECYCLE_BYTES
        {
            return;
        }
        // This is the sole producer. The consumer can only reduce the
        // reservation between the check and publication.
        self.retained.fetch_add(n, Ordering::Relaxed);
        if let Err(rtrb::PushError::Full(frame)) = self.recycle.push(std::mem::take(bytes)) {
            self.retained.fetch_sub(n, Ordering::Relaxed);
            *bytes = frame;
        }
    }
}

enum Slot {
    Data(Frame),
    Link(Lane),
}
impl Lane {
    fn starts_at(&mut self, at: u64) -> bool {
        if matches!(self.0.peek(), Ok(Slot::Link(_))) {
            let Ok(Slot::Link(next)) = self.0.pop() else {
                unreachable!()
            };
            *self = next;
        }
        matches!(self.0.peek(), Ok(Slot::Data(f)) if f.start == at)
    }
}
// A fenced writer may abandon a full chain. Drain links iteratively
// rather than recursively dropping a page per stack frame.
impl Drop for Lane {
    fn drop(&mut self) {
        while let Ok(slot) = self.0.pop() {
            if let Slot::Link(mut next) = slot {
                std::mem::swap(&mut self.0, &mut next.0);
            }
        }
    }
}

// Return data on the producer thread, after the previous turn and
// outside every shard guard. Control and read-only turns drain too.
pub(super) fn collect() {
    LANE.with_borrow_mut(|cached| {
        if let Some((_, sender)) = cached {
            let mut released = 0;
            POOL.with_borrow_mut(|pool| {
                while let Ok(mut bytes) = sender.returned.pop() {
                    released += bytes.capacity();
                    if pool.len() < POOL_CAP && bytes.capacity() <= 8192 {
                        bytes.clear();
                        pool.push(bytes);
                    }
                }
            });
            if released != 0 {
                sender.retained.fetch_sub(released, Ordering::Relaxed);
            }
            if sender.credit != 0
                && sender.budget.bytes.load(Ordering::Relaxed) >= MAX_INGRESS_BYTES / 2
            {
                let give = std::mem::take(&mut sender.credit);
                sender.budget.lease_holders.fetch_sub(1, Ordering::Relaxed);
                sender.budget.bytes.fetch_sub(give, Ordering::Relaxed);
            }
        }
    });
}

#[inline]
pub(crate) fn take_frame_buf() -> Vec<u8> {
    POOL.with_borrow_mut(Vec::pop).unwrap_or_default()
}

struct Frame {
    start: u64,
    end: u64,
    charge: usize,
    payload: Payload,
}

#[cfg(test)]
type Pause = (std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>);
fn channel(budget: std::sync::Arc<IngressBudget>) -> (Sender, Mailbox) {
    let (outgoing, incoming) = RingBuffer::new(SLOTS);
    let (recycle, returned) = RingBuffer::new(SLOTS);
    let retained = std::sync::Arc::new(AtomicUsize::new(0));
    (
        Sender {
            outgoing,
            returned,
            retained: retained.clone(),
            budget,
            credit: 0,
        },
        Mailbox {
            incoming: Lane(incoming),
            recycle,
            retained,
        },
    )
}

pub(crate) fn prepare() {
    FIRST.set(Some(channel(std::sync::Arc::new(IngressBudget::default()))));
}

thread_local! {
    static FIRST: std::cell::Cell<Option<(Sender,Mailbox)>> = const { std::cell::Cell::new(None) };
    #[cfg(test)]
    pub(super) static PAUSE: std::cell::Cell<Option<Pause>>=const{std::cell::Cell::new(None)};
    static LANE: RefCell<Option<(usize, Sender)>> = const {RefCell::new(None)};
    static POOL: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
}

#[repr(align(64))]
#[derive(Default)]
pub(super) struct AlignedU64(pub(super) AtomicU64);
impl std::ops::Deref for AlignedU64 {
    type Target = AtomicU64;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[repr(align(64))]
#[derive(Default)]
pub(super) struct AlignedUsize(pub(super) AtomicUsize);
impl std::ops::Deref for AlignedUsize {
    type Target = AtomicUsize;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[repr(align(64))]
pub(super) struct AlignedArcBudget(pub(super) std::sync::Arc<IngressBudget>);
impl Default for AlignedArcBudget {
    fn default() -> Self {
        Self(std::sync::Arc::new(IngressBudget::default()))
    }
}
impl std::ops::Deref for AlignedArcBudget {
    type Target = IngressBudget;
    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Default)]
pub(super) struct Ingress {
    pub(super) issued: AlignedU64,
    pub(super) completed: AlignedU64,
    pub(super) budget: AlignedArcBudget,
    waiting: AlignedUsize,
}

impl State {
    // next_ticket is the collected frontier, which can lag issuance.
    pub(super) fn gather(&mut self, limit: u64) {
        let nlanes = self.lanes.len();
        if nlanes == 0 {
            return;
        }
        while self.next_ticket < limit {
            let hint = self.last_lane.min(nlanes - 1);
            let origin = if self.lanes[hint].incoming.starts_at(self.next_ticket) {
                hint
            } else {
                let mut found = None;
                for offset in 1..nlanes {
                    let idx = (hint + offset) % nlanes;
                    if self.lanes[idx].incoming.starts_at(self.next_ticket) {
                        found = Some(idx);
                        break;
                    }
                }
                let Some(idx) = found else {
                    break;
                };
                self.last_lane = idx;
                idx
            };
            let Ok(Slot::Data(f)) = self.lanes[origin].incoming.0.pop() else {
                unreachable!()
            };
            self.next_ticket = f.end;
            self.queued_bytes += f.charge;
            match f.payload {
                Payload::Single(bytes) if (32..=RECYCLE_BYTES).contains(&bytes.capacity()) => {
                    self.pending.push(Payload::Return(origin, bytes));
                }
                other => self.pending.push(other),
            }
        }
    }
}

impl<const SYNC: bool> Committer<SYNC> {
    pub(super) fn issued(&self) -> u64 {
        self.ingress.issued.load(Ordering::Acquire)
    }

    pub(super) fn publish(
        &self,
        n: u64,
        payload: Payload,
        charge: usize,
    ) -> io::Result<(u64, usize)> {
        self.healthy()?;
        let id = self.identity();
        LANE.with_borrow_mut(|cached| {
            if cached
                .as_ref()
                .is_none_or(|(owner, tx)| *owner != id || tx.outgoing.is_abandoned())
            {
                *cached = Some((id, self.register()));
            }
            let sender = &mut cached.as_mut().unwrap().1;
            let tx = &mut sender.outgoing;
            if tx.slots() == 1 {
                let (next, rx) = RingBuffer::new(SLOTS);
                assert!(tx.push(Slot::Link(Lane(rx))).is_ok());
                *tx = next;
            }
            if self.ingress.issued.load(Ordering::Relaxed) > u64::MAX - n {
                return Err(exhausted());
            }
            // Strict credit-lease reservation: in_flight + sum(credits) <= MAX_INGRESS_BYTES.
            // Each lease holder retains strictly < LEASE_BYTES of unused credit, so
            // `reserved.saturating_sub(holders * LEASE_BYTES)` bounds actual in-flight bytes
            // for soft early-reply backpressure without hot-path atomic writes.
            let had_lease = sender.credit != 0;
            let reserved = if sender.credit >= charge {
                sender.credit -= charge;
                if sender.credit == 0 {
                    self.ingress
                        .budget
                        .lease_holders
                        .fetch_sub(1, Ordering::Relaxed);
                }
                self.ingress.budget.bytes.load(Ordering::Relaxed)
            } else {
                let need = charge - sender.credit;
                let want_lease = need.max(LEASE_BYTES);
                match self.ingress.budget.bytes.try_update(
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                    |used| {
                        let sum = used.checked_add(want_lease)?;
                        (sum <= MAX_INGRESS_BYTES).then_some(sum)
                    },
                ) {
                    Ok(prev) => {
                        sender.credit = sender.credit + want_lease - charge;
                        let has_lease = sender.credit != 0;
                        if !had_lease && has_lease {
                            self.ingress
                                .budget
                                .lease_holders
                                .fetch_add(1, Ordering::Relaxed);
                        } else if had_lease && !has_lease {
                            self.ingress
                                .budget
                                .lease_holders
                                .fetch_sub(1, Ordering::Relaxed);
                        }
                        prev + want_lease
                    }
                    Err(_) => {
                        let prev = self
                            .ingress
                            .budget
                            .bytes
                            .try_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                                let sum = used.checked_add(need)?;
                                (used == 0 || sum <= MAX_INGRESS_BYTES).then_some(sum)
                            })
                            .map_err(|_| io::Error::from(io::ErrorKind::WouldBlock))?;
                        sender.credit = 0;
                        if had_lease {
                            self.ingress
                                .budget
                                .lease_holders
                                .fetch_sub(1, Ordering::Relaxed);
                        }
                        prev + need
                    }
                }
            };
            let holders = self.ingress.budget.lease_holders.load(Ordering::Relaxed);
            let in_flight = reserved
                .saturating_sub(holders.saturating_mul(LEASE_BYTES))
                .max(charge);
            let start = self.ingress.issued.fetch_add(n, Ordering::AcqRel);
            if start > u64::MAX - n {
                if sender.credit == 0 && charge != 0 {
                    self.ingress
                        .budget
                        .lease_holders
                        .fetch_add(1, Ordering::Relaxed);
                }
                sender.credit += charge;
                return Err(exhausted());
            }
            #[cfg(test)]
            if let Some((signal, resume)) = PAUSE.take() {
                signal.send(()).unwrap();
                resume
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap();
            }
            let end = start + n;
            // This thread is the only producer. The slot cannot disappear.
            assert!(
                tx.push(Slot::Data(Frame {
                    start,
                    end,
                    charge,
                    payload
                }))
                .is_ok()
            );
            // Pair with the sleeper's recheck. No lock on ordinary pushes.
            std::sync::atomic::fence(Ordering::SeqCst);
            if self.ingress.waiting.load(Ordering::Acquire) != 0 {
                let _guard = self.state.lock();
                self.ready.notify_all();
            }
            self.healthy()?;
            Ok((end, in_flight))
        })
    }

    #[cold]
    fn register(&self) -> Sender {
        let (mut sender, mailbox) = FIRST
            .take()
            .unwrap_or_else(|| channel(self.ingress.budget.0.clone()));
        sender.budget = self.ingress.budget.0.clone();
        sender.credit = 0;
        let mut state = self.state.lock();
        // Only registration resizes the mailbox array. Keep no capacity
        // word in the hot state; the journal retains its original layout.
        let mut lanes = std::mem::take(&mut state.lanes).into_vec();
        // Origin indices are stable until every collected frame has
        // finished I/O, including when an embedded writer owns the journal.
        if state.journal.is_some() && state.pending.is_empty() {
            lanes.retain(|mailbox| {
                let lane = &mailbox.incoming;
                if !lane.0.is_abandoned() {
                    return true;
                }
                // rtrb detects abandonment with a relaxed Arc count. Acquire
                // the producer's final release before testing for trailing data.
                std::sync::atomic::fence(Ordering::Acquire);
                !lane.0.is_empty()
            });
        }
        lanes.push(mailbox);
        state.lanes = lanes.into_boxed_slice();
        sender
    }

    pub(super) fn release_bytes(&self, state: &mut State) {
        let charge = std::mem::take(&mut state.queued_bytes);
        if charge != 0 {
            self.ingress
                .budget
                .bytes
                .fetch_sub(charge, Ordering::Relaxed);
        }
    }

    // A descheduled producer blocks only its suffix. A writer with a
    // ready prefix submits it first; a waiter with no prefix sleeps.
    pub(super) fn wait_gap(
        &self,
        state: &mut parking_lot::MutexGuard<'_, State>,
    ) -> io::Result<()> {
        self.ingress.waiting.fetch_add(1, Ordering::Release);
        std::sync::atomic::fence(Ordering::SeqCst);
        let before = state.next_ticket;
        state.gather(self.issued());
        if state.next_ticket == before && !self.is_failed() {
            self.ready.wait(state);
        }
        self.ingress.waiting.fetch_sub(1, Ordering::Release);
        self.healthy()
    }

    // Embedded writers can share a journal with the TCP port. Join the
    // same sequence only when every earlier frame has been collected.
    pub(super) fn claim_locked(
        &self,
        state: &mut parking_lot::MutexGuard<'_, State>,
        n: u64,
    ) -> io::Result<u64> {
        loop {
            self.healthy()?;
            let limit = self.issued();
            state.gather(limit);
            if state.next_ticket < limit {
                self.wait_gap(state)?;
                continue;
            }
            let end = limit.checked_add(n).ok_or_else(exhausted)?;
            if self
                .ingress
                .issued
                .compare_exchange(limit, end, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return Ok(end);
            }
        }
    }
}

fn exhausted() -> io::Error {
    io::Error::other("commit ticket space exhausted; close and reopen the store")
}

#[cfg(test)]
pub(super) fn retained() -> usize {
    LANE.with_borrow(|lane| lane.as_ref().unwrap().1.retained.load(Ordering::Relaxed))
}

#[cfg(all(
    test,
    target_os = "linux",
    target_arch = "x86_64",
    feature = "fixed-clock",
    feature = "search"
))]
#[path = "../../tests/unit/commit_lanes_layout.rs"]
mod layout_tests;
