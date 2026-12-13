"""Incremental report-only arm. Apply after e86b85c3."""
from pathlib import Path
import sys
src=Path(sys.argv[1])/'crates/nazo-state-server/src'
p=src/'diagnostics.rs'
s=p.read_text()
def edit(a,b):
    global s
    assert s.count(a)==1,repr(a)
    s=s.replace(a,b)
edit('    fn totals(\n','''    fn recorded(&self) -> impl Iterator<Item = (usize, &[Counter; STRIPES])> {
        self.counters
            .get()
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(i, slot)| Some((i, slot.get()?.as_ref())))
    }
    fn totals(
''')
edit('''        let Some(all) = self.counters.get() else {
            return Vec::new();
        };
        let mut totals = Vec::new();
        for (index, slot) in all.iter().enumerate() {
            let Some(stripes) = slot.get() else { continue };''','''        let mut totals = Vec::new();
        for (index, stripes) in self.recorded() {''')
i=s.index('        if let Some(all) = self.counters.get() {',s.index('    pub(crate) fn reset(&self)'))
j=s.index('        self.events.lock()',i)
s=s[:i]+'''        for (_, stripes) in self.recorded() {
            for c in stripes {
                c.calls.store(0, Relaxed);
                c.nanos.store(0, Relaxed);
                c.failures.store(0, Relaxed);
                c.rejected.store(0, Relaxed);
                for bucket in &c.histogram {
                    bucket.store(0, Relaxed);
                }
            }
        }
'''+s[j:]
edit('''        if !commands && !latency && !stats {
            return String::new();
        }
        let totals = self.totals(latency, |_| true);''','''        let latency = latency && self.tracking.load(Relaxed);
        let details = commands || latency;
        let totals = if details {
            self.totals(latency, |_| true)
        } else {
            Vec::new()
        };''')
edit('''            let calls = totals.iter().map(|(_, t)| t.calls).sum::<u64>();''','''            // INFO STATS alone needs neither command names nor a vector of
            // per-command reports. Keep the same saturation within each command.
            let calls: u64 = if details {
                totals.iter().map(|(_, t)| t.calls).sum()
            } else {
                self.recorded()
                    .map(|(_, stripes)| {
                        stripes.iter().fold(0u64, |n, c| n.saturating_add(c.calls.load(Relaxed)))
                    })
                    .sum()
            };''')
edit('        if latency && self.tracking.load(Relaxed) {','        if latency {')
p.write_text(s)
p=src/'session/info.rs'
s=p.read_text()
edit('    let mut text = String::new();\n','')
edit('    text.push_str(&shared.clients.diagnostics.info(', '    let mut text = shared.clients.diagnostics.info(')
edit('        section(b"STATS"),\n    ));','        section(b"STATS"),\n    );')
p.write_text(s)
