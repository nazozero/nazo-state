// H J26. Standalone control, no product default.
const LANES: usize = 8;
const BUSY: usize = usize::MAX;
use std::sync::atomic::Ordering::SeqCst;
static NEXT: AtomicUsize = AtomicUsize::new(0);
thread_local! { static LANE: usize = NEXT.fetch_add(1, Ordering::Relaxed) % LANES; }

#[derive(Default)]
#[repr(C)]
struct Lane([AtomicUsize; 4], [usize; 4]);
impl Lane {
    #[inline]
    fn add(&self, offset: usize, total: &AtomicUsize, delta: usize) {
        let minus = delta > isize::MAX as usize;
        let amount = if minus {delta.wrapping_neg()} else {delta};
        let cell = &self.0[offset + usize::from(minus)];
        let old = cell.load(Ordering::Relaxed);
        if amount >= BUSY - old ||
            cell.compare_exchange_weak(old,old + amount,SeqCst,Ordering::Relaxed).is_err() {
            total.fetch_add(delta, SeqCst);
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub(super) struct Totals {
    allocated: AtomicUsize,
    peak: AtomicUsize,
    payload: AtomicUsize,
    keys: AtomicUsize,
    owner: AtomicUsize,
    readers: parking_lot::Mutex<()>,
    lanes: [Lane;LANES],
}
impl Totals {
    pub(super) fn allocated(&self)->usize { self.allocated.load(Ordering::Relaxed) }
    pub(super) fn add_base(&self, bytes:usize) {
        let size=self.allocated.fetch_add(bytes, Ordering::Relaxed).saturating_add(bytes);
        self.peak.fetch_max(size,Ordering::Relaxed);
    }
    #[cold]
    fn first(&self, id: usize) -> bool {
        match self.owner.compare_exchange(0,id,SeqCst,SeqCst) {
            Ok(_) => true,
            Err(v) if v == id => true,
            Err(_) => {self.owner.store(BUSY,SeqCst); false}
        }
    }
    #[inline]
    fn adjust(&self, bytes: usize, keys: usize) {
        let index=LANE.with(|l|*l);
        let owner=self.owner.load(SeqCst);
        if owner==index+1 || (owner!=BUSY && self.first(index+1)) {
            if bytes!=0 {self.payload.fetch_add(bytes,SeqCst);}
            if keys!=0 {self.keys.fetch_add(keys,SeqCst);}
        } else {
            let lane=&self.lanes[index];
            if bytes!=0 {lane.add(0,&self.payload,bytes);}
            if keys!=0 {lane.add(2,&self.keys,keys);}
        }
    }
    fn publish(&self, before: MemoryUsage, after: MemoryUsage) {
        if before.allocated_bytes!=after.allocated_bytes {
            let delta=after.allocated_bytes.wrapping_sub(before.allocated_bytes);
            let cur=self.allocated.fetch_add(delta,Ordering::Relaxed).wrapping_add(delta);
            if cur>self.peak.load(Ordering::Relaxed){ self.peak.fetch_max(cur,Ordering::Relaxed); }
        }
        if before.payload_bytes!=after.payload_bytes || before.keys!=after.keys {
            self.adjust(after.payload_bytes.wrapping_sub(before.payload_bytes),after.keys.wrapping_sub(before.keys));
        }
    }
    fn direct(&self)->MemoryUsage {
        MemoryUsage { allocated_bytes:self.allocated(), peak_bytes:self.peak.load(Ordering::Relaxed),
          payload_bytes:self.payload.load(SeqCst),keys:self.keys.load(SeqCst) }
    }
    pub(super) fn read(&self)->MemoryUsage {
        let direct=self.direct();
        if self.owner.load(SeqCst)!=BUSY {return direct;}
        self.collect()
    }
    fn combine(mut value:MemoryUsage, totals:[[usize;4];LANES])->MemoryUsage {
        for [a,b,c,d] in totals {
            value.payload_bytes=value.payload_bytes.wrapping_add(a).wrapping_sub(b);
            value.keys=value.keys.wrapping_add(c).wrapping_sub(d);
        }
        value
    }
    #[inline(never)]
    fn collect(&self)->MemoryUsage {
        let before=self.lanes.each_ref().map(|lane| lane.0.each_ref().map(|v|v.load(SeqCst)));
        let value=self.direct();
        for (lane,old) in self.lanes.iter().zip(before.iter()) {
            for (cell,a) in lane.0.iter().zip(old) {
                if *a==BUSY || cell.load(SeqCst)!=*a {return self.freeze();}
            }
        }
        Self::combine(value,before)
    }
    #[cold]
    fn freeze(&self)->MemoryUsage {
        let _r=self.readers.lock();
        let before=self.lanes.each_ref().map(|lane|lane.0.each_ref().map(|v|v.swap(BUSY,SeqCst)));
        let value=self.direct();
        for (lane,old) in self.lanes.iter().zip(before.iter()) {
            for (cell,a) in lane.0.iter().zip(old){cell.store(*a,SeqCst);}
        }
        Self::combine(value,before)
    }
}
