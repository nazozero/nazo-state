# Optimistic upper control, not a shipping candidate: samples across lanes can be torn.
from pathlib import Path
p=Path("src/byte_memory/usage.rs")
s=p.read_text().replace("struct Lane(parking_lot::Mutex<(usize,usize)>, [u64;5]);","struct Lane(AtomicUsize,AtomicUsize,[u64;6]);")
i=s.index("        let mut lane=self.totals")
j=s.index("    }\n    fn publish",i)
s=s[:i]+'''        let lane=&self.totals.lanes[self.id%LANES];
        if prev!=next { Totals::delta(&lane.0,prev,next); }
        if keys_before!=keys_after { Totals::delta(&lane.1,keys_before,keys_after); }
'''+s[j:]
s=s.replace('        let lanes=self.lanes.each_ref().map(|s|s.0.lock());','').replace('for lane in &lanes','for lane in &self.lanes').replace('+=lane.0;','+=lane.0.load(Ordering::Relaxed);').replace('+=lane.1;','+=lane.1.load(Ordering::Relaxed);')
p.write_text(s)
