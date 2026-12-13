"""One shard guard already owns every change to the resident payload."""
from pathlib import Path
import sys
root=Path(sys.argv[1])/'src/byte_memory'
def change(s,a,b,n=1):
    assert s.count(a)==n,(a,s.count(a),n)
    return s.replace(a,b)
p=root/'mod.rs'
p.write_text(change(p.read_text(),'self.totals.read()','self.totals.read(&self.shards)'))
p=root/'usage.rs'
s=p.read_text()
s=change(s,"    payload: AtomicUsize,","    payload: AtomicUsize,\n    collecting: AtomicUsize,")
s=change(s,"    fn publish(&self, before: MemoryUsage, after: MemoryUsage) {",'''    pub(super) fn allocated(&self) -> usize { self.allocated.load(Ordering::Relaxed) }
    fn publish(&self, account: &Account, before: MemoryUsage, after: MemoryUsage) {''')
s=change(s,"Self::delta(&self.payload, before.payload_bytes, after.payload_bytes);","account.resize(before.payload_bytes, after.payload_bytes);")
s=change(s,"    pub(super) fn read(&self) -> MemoryUsage {",'''    // A pair of identical collects brackets a snapshot of the overflow
    // counter. Positive and negative movements never cancel within a sum.
    // At most 65536 cells of each sign. A saturated cell never wraps.
    fn collect(shards:&[super::Shard]) -> (u128,u128) {
        let (mut plus,mut minus)=(0,0);
        for s in shards {
            let a=&s.table.totals;
            plus+=a.plus.load(Ordering::Acquire) as u128;
            minus+=a.minus.load(Ordering::Acquire) as u128;
        }
        (plus,minus)
    }
    fn payload(&self,shards:&[super::Shard])->usize {
        let mut before=Self::collect(shards);
        let mut announced=false;
        loop {
            let common=self.payload.load(Ordering::SeqCst);
            let after=Self::collect(shards);
            if before==after {
                if announced { self.collecting.fetch_sub(1,Ordering::SeqCst); }
                return common.wrapping_add(after.0 as usize).wrapping_sub(after.1 as usize);
            }
            if !announced {
                // Only direct changes to the shared word when actual overlap
                // forces a retry. In-flight writes may finish once per shard.
                self.collecting.fetch_add(1,Ordering::SeqCst);
                announced=true;
            }
            before=after;
        }
    }
    pub(super) fn read(&self, shards:&[super::Shard]) -> MemoryUsage {''')
s=change(s,"payload_bytes: self.payload.load(Ordering::Relaxed)","payload_bytes: self.payload(shards)")
s=change(s,'''    totals: Arc<Totals>,
}''','''    totals: Account,
}
// The current writer is unique under TableLock, including exclusive
// access through &mut. A reader never needs to take the table lock.
struct Account {
    all: Arc<Totals>,
    plus: AtomicUsize,
    minus: AtomicUsize,
}
impl Account {
    fn resize(&self, before:usize, after:usize) {
        let dst=if after>before { &self.plus } else { &self.minus };
        if let Some(next)=dst.load(Ordering::Relaxed).checked_add(after.abs_diff(before))
            && self.all.collecting.load(Ordering::SeqCst)==0
        {
            dst.store(next,Ordering::Release);
        } else {
            self.all.payload.fetch_add(after.wrapping_sub(before),Ordering::SeqCst);
        }
    }
    fn publish(&self,before:MemoryUsage,after:MemoryUsage) {self.all.publish(self,before,after);}
}''')
s=change(s,"            totals,\n        }","            totals: Account { all:totals, plus:AtomicUsize::new(0), minus:AtomicUsize::new(0) },\n        }")
s=change(s,"totals: &'a Totals,","totals: &'a Account,",3)
s=change(s,"Totals::delta(&pending.totals.payload, prev, val.len());","pending.totals.resize(prev,val.len());")
p.write_text(s)
