# Diagnostic only. Fixed-size exact live counts, separate pressure counters.
from pathlib import Path
p=Path("src/byte_memory/mod.rs")
s=p.read_text().replace('map(|_| Shard {\n                    table: TableLock::new(totals.clone()),','map(|id| Shard {\n                    table: TableLock::new(totals.clone(), id),')
assert "totals.clone(), id" in s
p.write_text(s)
p=Path("src/byte_memory/usage.rs")
s=p.read_text()
s=s.replace('    payload: AtomicUsize,\n    keys: AtomicUsize,','    lanes: [Lane; LANES],')
s=s.replace('impl Totals {','''const LANES:usize=8;
#[derive(Default)]
#[repr(C)]
struct Lane(parking_lot::Mutex<(usize,usize)>, [u64;5]);
struct Account {
    totals:Arc<Totals>,
    id: usize,
}
impl Account {
    #[inline]
    fn adjust(&self, prev:usize, next:usize, keys_before:usize, keys_after:usize) {
        let mut lane=self.totals.lanes[self.id%LANES].0.lock();
        lane.0=lane.0-prev+next;
        lane.1=lane.1-keys_before+keys_after;
    }
    fn publish(&self, before:MemoryUsage, after:MemoryUsage) {
        if before.allocated_bytes!=after.allocated_bytes {
            let totals=&self.totals;
            let current=Totals::delta(&totals.allocated,before.allocated_bytes,after.allocated_bytes);
            if current>totals.peak.load(Ordering::Relaxed) {
                totals.peak.fetch_max(current,Ordering::Relaxed);
            }
        }
        if before.keys!=after.keys || before.payload_bytes!=after.payload_bytes {
            self.adjust(before.payload_bytes,after.payload_bytes,before.keys,after.keys);
        }
    }
}
impl Totals {''')
i=s.index('    fn publish(&self, before: MemoryUsage')
j=s.index('pub(crate) struct TableLock',i)
s=s[:i]+'''    pub(super) fn read(&self)-> MemoryUsage {
        let lanes=self.lanes.each_ref().map(|s|s.0.lock());
        let mut snapshot=MemoryUsage {
            allocated_bytes:self.allocated.load(Ordering::Relaxed),
            peak_bytes:self.peak.load(Ordering::Relaxed),
            ..MemoryUsage::default()
        };
        for lane in &lanes{
            snapshot.payload_bytes+=lane.0;
            snapshot.keys+=lane.1;
        }
        snapshot
    }
}

'''+s[j:]
s=s.replace("totals: Arc<Totals>,","totals: Account,").replace("totals: &'a Totals,","totals: &'a Account,").replace("fn new(totals: Arc<Totals>)","fn new(totals: Arc<Totals>, id:usize)").replace("inner: RwLock::new(Table::default()),\n            totals,","inner: RwLock::new(Table::default()),\n            totals:Account{totals,id},")
s=s.replace('Totals::delta(&pending.totals.payload, prev, val.len());','pending.totals.adjust(prev, val.len(),0,0);')
assert 'pending.totals.adjust' in s
p.write_text(s)
