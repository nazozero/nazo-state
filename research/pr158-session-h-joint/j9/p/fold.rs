// Live payload and keys are exact per field. Allocation and high water marks
// always update directly, including during an inspection.
const LANES: usize = 8;
const CLOSED: usize = 1 << (usize::BITS - 1);
static NEXT: AtomicUsize = AtomicUsize::new(0);
thread_local! {static LANE: usize = NEXT.fetch_add(1,Ordering::Relaxed) % LANES;}

#[repr(C)]
struct Lane {
    payload: AtomicUsize,
    keys: AtomicUsize,
    _gap: [usize; 6],
}
impl Default for Lane {
    fn default() -> Self {
        Self { payload: AtomicUsize::new(CLOSED), keys: AtomicUsize::new(CLOSED), _gap: [0;6] }
    }
}
impl Lane {
    #[inline]
    fn add(slot:&AtomicUsize, primary:&AtomicUsize, change:usize) {
        let old=slot.load(Ordering::Relaxed);
        let next=old.wrapping_add(change);
        // Never encode the close marker as a value. A reader, another
        // updater or a spurious failure sends this delta to the primary.
        if old==CLOSED || next==CLOSED ||
            slot.compare_exchange_weak(old,next,Ordering::SeqCst,Ordering::Relaxed).is_err() {
            primary.fetch_add(change,Ordering::SeqCst);
        }
    }
}
#[derive(Default)]
pub(super) struct Totals {
    allocated: AtomicUsize,
    peak: AtomicUsize,
    keys: AtomicUsize,
    payload: AtomicUsize,
    generation: AtomicUsize,
    transition: parking_lot::Mutex<()>,
    lanes: [Lane;LANES],
}
impl Totals {
    pub(super) fn add_base(&self, bytes:usize) {
        let current=self.allocated.fetch_add(bytes,Ordering::Relaxed).saturating_add(bytes);
        self.peak.fetch_max(current,Ordering::Relaxed);
    }
    pub(super) fn allocated(&self)->usize {
        self.allocated.load(Ordering::Relaxed)
    }
    #[inline]
    fn update(primary:&AtomicUsize, change:usize) -> bool {
        if change==0{return false}
        let before=primary.load(Ordering::Relaxed);
        primary.fetch_add(change,Ordering::SeqCst)!=before
    }
    #[inline]
    fn adjust(&self, bytes:usize, keys:usize) {
        let round=self.generation.load(Ordering::Relaxed);
        if round & 1 == 0 {
            // This is only a contention signal. Both updates always execute.
            let conflict=Self::update(&self.payload,bytes) | Self::update(&self.keys,keys);
            if conflict {self.split(round)}
            return
        }
        let lane=&self.lanes[LANE.with(|i| *i)];
        if bytes!=0 {Lane::add(&lane.payload,&self.payload,bytes)}
        if keys!=0 {Lane::add(&lane.keys,&self.keys,keys)}
    }
    #[cold]
    fn split(&self, round:usize) {
        // Writers never wait or issue the delta again. A reader may already
        // have completed a newer collection. Never reuse a generation.
        let Some(_guard)=self.transition.try_lock() else {return};
        if self.generation.load(Ordering::Relaxed)!=round || round==usize::MAX-1 {return}
        self.generation.store(round+1,Ordering::SeqCst);
        for slot in &self.lanes {
            slot.payload.store(0,Ordering::Release);
            slot.keys.store(0,Ordering::Release);
        }
    }
    fn publish(&self, before:MemoryUsage, after:MemoryUsage) {
        if before.allocated_bytes!=after.allocated_bytes {
            let delta=after.allocated_bytes.wrapping_sub(before.allocated_bytes);
            let current=self.allocated.fetch_add(delta,Ordering::Relaxed).wrapping_add(delta);
            if current>self.peak.load(Ordering::Relaxed) {
                self.peak.fetch_max(current,Ordering::Relaxed);
            }
        }
        if before.payload_bytes!=after.payload_bytes || before.keys!=after.keys {
            self.adjust(after.payload_bytes.wrapping_sub(before.payload_bytes),
                        after.keys.wrapping_sub(before.keys))
        }
    }
    fn direct(&self)->MemoryUsage{
        MemoryUsage{
            allocated_bytes:self.allocated(),
            payload_bytes:self.payload.load(Ordering::SeqCst),
            keys:self.keys.load(Ordering::SeqCst),
            peak_bytes:self.peak.load(Ordering::Relaxed),
        }
    }
    pub(super) fn read(&self)->MemoryUsage {
        let first=self.generation.load(Ordering::SeqCst);
        if first & 1 == 0 {
            let totals=self.direct();
            if self.generation.load(Ordering::SeqCst)==first {return totals}
        }
        self.fold()
    }
    #[cold]
    fn fold(&self)->MemoryUsage {
        let _guard=self.transition.lock();
        let round=self.generation.load(Ordering::Relaxed);
        if round & 1 != 0 {
            let mut bytes=0usize;
            let mut keys=0usize;
            for slot in &self.lanes {
                bytes=bytes.wrapping_add(slot.payload.swap(CLOSED,Ordering::SeqCst));
                keys=keys.wrapping_add(slot.keys.swap(CLOSED,Ordering::SeqCst));
            }
            if bytes!=0 {self.payload.fetch_add(bytes,Ordering::SeqCst);}
            if keys!=0 {self.keys.fetch_add(keys,Ordering::SeqCst);}
            self.generation.store(round+1,Ordering::SeqCst);
        }
        self.direct()
    }
}
