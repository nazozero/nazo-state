"""Keep a single short borrow to establish the CPU checkpoint and the owner,
instead of first borrowing the same context for availability and then for the sample."""
from pathlib import Path
p=Path('crates/nazo-state-server/src/diagnostics.rs')
s=p.read_text()
i=s.index('        let enabled = previous.is_none_or')
j=s.index('            ACTIVE.set(',i)
s=s[:i]+'''        // Some(None) is an observed command without a CPU checkpoint.
        let sample = if previous.is_some_and(|active| active.key == key) {
            None
        } else {
            CONTEXT.with_borrow(|context| context.as_ref().map(|c| c.cpu.get()))
        };
        if sample.is_some() {
''' +s[j:]
s=s.replace('start: enabled.then(Instant::now),','start: sample.map(|_| Instant::now()),')
i=s.index('            cpu: if enabled {')
j=s.index('            thread: Default',i)
s=s[:i]+'            cpu: sample.flatten(),\n'+s[j:]
p.write_text(s)
