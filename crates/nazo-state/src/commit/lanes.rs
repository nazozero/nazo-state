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
const MAX_INGRESS_BYTES: usize = 64 * 1024 * 1024;
struct Lane(rtrb::Consumer<Slot>);
pub(super) struct Mailbox {
    incoming: Lane,
    recycle: Producer<Vec<u8>>,
    retained: std::sync::Arc<AtomicUsize>,
}

struct Sender {
    outgoing: Producer<Slot>,
    returned: rtrb::Consumer<Vec<u8>>,
    retained: std::sync::Arc<AtomicUsize>,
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
    fn peek_start(&mut self) -> u64 {
        loop {
            match self.0.peek() {
                Ok(Slot::Link(_)) => {
                    let Ok(Slot::Link(next)) = self.0.pop() else {
                        unreachable!()
                    };
                    *self = next;
                }
                Ok(Slot::Data(f)) => return f.start,
                Err(_) => return u64::MAX,
            }
        }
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
fn channel() -> (Sender, Mailbox) {
    let (outgoing, incoming) = RingBuffer::new(SLOTS);
    let (recycle, returned) = RingBuffer::new(SLOTS);
    let retained = std::sync::Arc::new(AtomicUsize::new(0));
    (
        Sender {
            outgoing,
            returned,
            retained: retained.clone(),
        },
        Mailbox {
            incoming: Lane(incoming),
            recycle,
            retained,
        },
    )
}

fn registered(id: usize, cached: Option<&(usize, Sender)>) -> bool {
    cached.is_some_and(|(owner, tx)| *owner == id && !tx.outgoing.is_abandoned())
}

pub(crate) fn prepare(id: usize) {
    // A deferred worker serves many tasks, including read-only ones before
    // it ever registers its first lane.
    if !LANE.with_borrow(|cached| registered(id, cached.as_ref())) {
        FIRST.with_borrow_mut(|first| {
            first.get_or_insert_with(channel);
        });
    }
}

thread_local! {
    static FIRST: RefCell<Option<(Sender, Mailbox)>> = const { RefCell::new(None) };
    #[cfg(test)]
    pub(super) static PAUSE: std::cell::Cell<Option<Pause>>=const{std::cell::Cell::new(None)};
    static LANE: RefCell<Option<(usize, Sender)>> = const {RefCell::new(None)};
    static POOL: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
    static HEADS: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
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

#[derive(Default)]
pub(super) struct Ingress {
    pub(super) issued: AlignedU64,
    pub(super) completed: AlignedU64,
    pub(super) bytes: AlignedUsize,
    waiting: AlignedUsize,
}

impl State {
    // next_ticket is the collected frontier, which can lag issuance.
    pub(super) fn gather(&mut self, limit: u64) {
        let nlanes = self.lanes.len();
        if nlanes == 0 || self.next_ticket >= limit {
            return;
        }
        // Most short runs come from one producer. Avoid touching scratch space
        // until we actually need to search another lane.
        let hint = self.last_lane.min(nlanes - 1);
        while self.lanes[hint].incoming.peek_start() == self.next_ticket {
            self.pop_lane(hint);
            if self.next_ticket >= limit {
                return;
            }
        }
        if nlanes == 1 {
            return;
        }

        // Only this consumer can advance a nonempty head. An empty lane may
        // publish at any time, so retry unknown heads on a cache miss. Reuse
        // capacity only: registration can renumber lanes between gathers.
        HEADS.with_borrow_mut(|heads| {
            heads.clear();
            heads.resize(nlanes, u64::MAX);
            while self.next_ticket < limit {
                let ticket = self.next_ticket;
                let origin = heads.iter().position(|&head| head == ticket).or_else(|| {
                    heads.iter_mut().enumerate().find_map(|(idx, head)| {
                        if *head == u64::MAX {
                            *head = self.lanes[idx].incoming.peek_start();
                        }
                        (*head == ticket).then_some(idx)
                    })
                });
                let Some(idx) = origin else {
                    break;
                };
                self.last_lane = idx;
                self.pop_lane(idx);
                heads[idx] = self.lanes[idx].incoming.peek_start();
            }
        });
    }

    #[inline]
    fn pop_lane(&mut self, origin: usize) {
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

impl<const SYNC: bool> Committer<SYNC> {
    pub(crate) fn issued(&self) -> u64 {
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
            if !registered(id, cached.as_ref()) {
                *cached = Some((id, self.register()));
            }
            let sender = &mut cached.as_mut().unwrap().1;
            let tx = &mut sender.outgoing;
            if tx.slots() == 1 {
                let (next, rx) = RingBuffer::new(SLOTS);
                assert!(tx.push(Slot::Link(Lane(rx))).is_ok());
                *tx = next;
            }
            // Charge only outstanding frames. An empty queue admits one oversized
            // frame, including the WAL overhead of a maximum-size bulk value.
            let previous = self
                .ingress
                .bytes
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                    let sum = used.checked_add(charge)?;
                    (used == 0 || sum <= MAX_INGRESS_BYTES).then_some(sum)
                })
                .map_err(|_| io::Error::from(io::ErrorKind::WouldBlock))?;
            let in_flight = previous + charge;
            // Check and reserve together: concurrent lanes must never wrap the prefix.
            let Ok(start) =
                self.ingress
                    .issued
                    .try_update(Ordering::AcqRel, Ordering::Relaxed, |issued| {
                        issued.checked_add(n)
                    })
            else {
                self.ingress.bytes.fetch_sub(charge, Ordering::Relaxed);
                return Err(exhausted());
            };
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
        let (sender, mailbox) = FIRST.take().unwrap_or_else(channel);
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
            self.ingress.bytes.fetch_sub(charge, Ordering::Relaxed);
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

#[cfg(test)]
#[path = "../../tests/unit/commit/lanes.rs"]
mod tests;

#[cfg(all(
    test,
    target_os = "linux",
    target_arch = "x86_64",
    feature = "fixed-clock",
    feature = "search"
))]
#[path = "../../tests/unit/commit_lanes_layout.rs"]
mod layout_tests;
