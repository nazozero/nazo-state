"""Production variants. No diagnostic switch or change to the count/clock policy."""
from pathlib import Path
import sys
arm=sys.argv[1]
src=Path(arm)/'crates/nazo-state-server/src'
p=src/'diagnostics.rs'
s=p.read_text()
def fix(s,a,b):
    assert s.count(a)==1,(a,s.count(a))
    return s.replace(a,b)
if arm in ('order','row','joint','inner'):
    s=fix(s,'struct Counter {','''// Keep a stripe's counts next to its own low latency buckets. With the
// array first, the next stripe's first bucket can neighbor these counts.
#[repr(C)]
struct Counter {''')
if arm in ('probe','inner'):
    # Keep catch-all begin for direct calls. Don't start or finish a second
    # guard for the same live argument vector. Keep location publication.
    i=s.index('    pub(crate) fn location(self, database:')
    j=s.index('        ACTIVE.update(',i)
    k=s.index('        self\n    }',j)
    before=s[i:j]
    s=s[:i]+'''    // A wire/embedded command already owns this turn. Direct calls and
    // nested commands with their own argv retain independent observations.
    #[inline]
    pub(crate) fn dispatch(
        args: Args<'_>,
        location: impl FnOnce() -> (u64, bool),
    ) -> Option<Self> {
        if ACTIVE.get().is_some_and(|active| active.key == (args.at(0).as_ptr() as usize, args.len())) {
            let (database, script) = location();
            Self::locate(database, script);
            None
        } else {
            let probe = Self::start(args);
            let (database, script) = location();
            Some(probe.location(database, script))
        }
    }

    fn locate(database: u64, script: bool) {
'''+s[j:k]+'''    }
'''+before+'''        Self::locate(database, script);
'''+s[k:]
    q=src/'engine.rs'
    v=fix(q.read_text(),'''    let observation = crate::diagnostics::Probe::start(args)
        .location(db.replication_database(), db.script_mode());''','''    let observation = crate::diagnostics::Probe::dispatch(args, || (db.replication_database(), db.script_mode()));''')
    v=fix(v,'''    observation.finish(args, out.get(start..).unwrap_or_default(), 0);''','''    if let Some(observation) = observation {
        observation.finish(args, out.get(start..).unwrap_or_default(), 0);
    }''')
    q.write_text(v)
p.write_text(s)
