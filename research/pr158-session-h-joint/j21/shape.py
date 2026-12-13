"""Split the existing call count into tracked first bucket and its complement."""
from pathlib import Path
p=Path('split/crates/nazo-state-server/src/diagnostics.rs')
s=p.read_text()
def edit(before,after,n=1):
    global s
    assert s.count(before)==n, before
    s=s.replace(before,after)
edit('    calls: AtomicU64,','    other_calls: AtomicU64,')
edit('            calls: AtomicU64::new(0),','            other_calls: AtomicU64::new(0),')
edit('impl Default for Counter {','''impl Counter {
    // The first latency bucket already counts these calls. All other calls,
    // including those with tracking disabled, accumulate in the other word.
    // Read the bucket once even if the caller also requests a histogram.
    fn calls_and_first(&self) -> (u64, u64) {
        let first = self.histogram[0].load(Relaxed);
        (self.other_calls.load(Relaxed).wrapping_add(first), first)
    }
}
impl Default for Counter {''')
edit('            c.calls.fetch_add(1, Relaxed);','''            let tracking = self.tracking.load(Relaxed);
            let first = tracking && micros <= upper(0);
            if first {
                c.histogram[0].fetch_add(1, Relaxed);
            } else {
                c.other_calls.fetch_add(1, Relaxed);
            }''')
edit('''            if self.tracking.load(Relaxed) {
                let bucket = (64 - micros.max(1).leading_zeros()) as usize - 1;''','''            if tracking && !first {
                let bucket = (64 - micros.leading_zeros()) as usize - 1;''')
edit('''                t.calls = t.calls.saturating_add(c.calls.load(Relaxed));''','''                let (calls, first) = c.calls_and_first();
                t.calls = t.calls.saturating_add(calls);''')
edit('''                    for (to, from) in t.histogram.iter_mut().zip(&c.histogram) {''','''                    t.histogram[0] = t.histogram[0].saturating_add(first);
                    for (to, from) in t.histogram[1..].iter_mut().zip(&c.histogram[1..]) {''')
edit('c.calls.store(0, Relaxed);','c.other_calls.store(0, Relaxed);')
edit('n.saturating_add(c.calls.load(Relaxed))','n.saturating_add(c.calls_and_first().0)')
p.write_text(s.rstrip()+'\n\n'+Path('checks.rs').read_text())
