# Use with scan. A conflicting write vetoes the first pass. Only a retried
# snapshot requires a publication to wait for a bounded second pass.
from pathlib import Path
p=Path("src/byte_memory/usage.rs")
s=p.read_text()
i=s.index('#[derive(Default)]\npub(super) struct Totals')
j=s.index('pub(crate) struct TableLock',i)
s=s[:i]+'''// Bound the observation work independently of the number of shards. Each
// shard always publishes to the same lane under its original table guard.
const LANES:usize=8;
#[derive(Default)]
#[repr(C)]
struct Lane {
    payload: AtomicUsize,
    keys: AtomicUsize,
    _pad: [u64;6],
}

#[derive(Default)]
pub(super) struct Totals {
    allocated: AtomicUsize,
    peak: AtomicUsize,
    lanes: [Lane;LANES],
    reader: parking_lot::Mutex<()>,
    phase: std::sync::atomic::AtomicU8,
}

const IDLE:u8=0;
const SAMPLE:u8=1;
const RETRY:u8=2;
const CUT:u8=3;

struct Account {
    totals: Arc<Totals>,
    id: usize,
}
impl Account {
    #[inline]
    fn adjust(&self, before:usize, after:usize, old_keys:usize, keys:usize) {
        let totals=&self.totals;
        let lane=&totals.lanes[self.id%LANES];
        if before!=after {
            lane.payload.fetch_add(after.wrapping_sub(before), Ordering::SeqCst);
        }
        if old_keys!=keys {
            lane.keys.fetch_add(keys.wrapping_sub(old_keys), Ordering::SeqCst);
        }
        if totals.phase.load(Ordering::SeqCst)!=IDLE {
            totals.overlap();
        }
    }
    fn publish(&self,before:MemoryUsage,after:MemoryUsage){
        let prev=before.allocated_bytes;
        let next=after.allocated_bytes;
        if prev!=next {
            let totals=&self.totals;
            let delta=next.wrapping_sub(prev);
            let current=totals.allocated.fetch_add(delta,Ordering::Relaxed).wrapping_add(delta);
            if current>totals.peak.load(Ordering::Relaxed){
                totals.peak.fetch_max(current,Ordering::Relaxed);
            }
        }
        if before.keys!=after.keys || before.payload_bytes!=after.payload_bytes{
            self.adjust(before.payload_bytes, after.payload_bytes, before.keys, after.keys);
        }
    }
}
impl Totals {
    pub(super) fn add_base(&self, bytes:usize){
        let current=self.allocated.fetch_add(bytes,Ordering::Relaxed).saturating_add(bytes);
        self.peak.fetch_max(current,Ordering::Relaxed);
    }
    pub(super) fn allocated(&self)->usize {
        self.allocated.load(Ordering::Relaxed)
    }
    #[cold]
    fn overlap(&self) {
        // A writer not included in a sample cannot release its table guard
        // during that sample. Invalidate the optimistic pass or complete
        // after the cut. The reader never accesses tables or runs user code.
        if self.phase.compare_exchange(SAMPLE,RETRY,Ordering::SeqCst,Ordering::SeqCst)==Err(CUT) {
            drop(self.reader.lock());
        }
    }
    fn collect(&self) -> MemoryUsage {
        let mut view=MemoryUsage{allocated_bytes:self.allocated(),..MemoryUsage::default()};
        for lane in &self.lanes{
            view.payload_bytes=view.payload_bytes.wrapping_add(lane.payload.load(Ordering::SeqCst));
            view.keys=view.keys.wrapping_add(lane.keys.load(Ordering::SeqCst));
        }
        view.peak_bytes=self.peak.load(Ordering::Relaxed);
        view
    }
    pub(super) fn read(&self)->MemoryUsage{
        let _guard=self.reader.lock();
        self.phase.store(SAMPLE,Ordering::SeqCst);
        let first=self.collect();
        if self.phase.swap(IDLE,Ordering::SeqCst)==SAMPLE {
            return first;
        }
        self.phase.store(CUT,Ordering::SeqCst);
        let last=self.collect();
        self.phase.store(IDLE,Ordering::SeqCst);
        last
    }
}

'''+s[j:]
p.write_text(s)
