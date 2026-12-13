"""Bind the immutable statistics owner once at client registration."""
from pathlib import Path
root=Path('bound/crates/nazo-state-server/src')
p=root/'client.rs'
s=p.read_text()
def change(a,b):
    global s
    assert s.count(a)==1,a
    s=s.replace(a,b)
change('pub(crate) struct Record {', '''struct Registration {
    origin: Instant,
    stats: Arc<crate::diagnostics::Stats>,
}
pub(crate) struct Record {''')
change('    created: Instant,\n    origin: OnceLock<Instant>,','    created: Instant,\n    registration: OnceLock<Registration>,')
change('            origin: OnceLock::new(),','            registration: OnceLock::new(),')
change('    pub(crate) fn slow_identity(','''    pub(super) fn registered_stats(&self) -> Option<&Arc<crate::diagnostics::Stats>> {
        self.registration.get().map(|r| &r.stats)
    }
    pub(crate) fn slow_identity(''')
change('if let Some(origin) = self.origin.get() {','if let Some(registered) = self.registration.get() {')
change('at.saturating_duration_since(*origin)\n                    .as_millis()', 'at.saturating_duration_since(registered.origin)\n                    .as_millis()')
change('''.origin
            .get()
            .map_or(0, |origin| origin.elapsed()''','''.registration
            .get()
            .map_or(0, |r| r.origin.elapsed()''')
change('let _ = record.origin.set(origin);','let _ = record.registration.set(Registration{origin,stats:self.diagnostics.clone()});')
p.write_text(s)
p=root/'diagnostics.rs'
s=p.read_text()
change('    stats: Arc<Stats>,','''    // The active client already keeps its registration alive. Only a
    // detached record or a different registry requires a separate owner.
    separate: Option<Arc<Stats>>,''')
change('#[derive(Clone, Copy)]\nstruct Active {','''impl Context {
    fn stats(&self) -> &Stats {
        self.separate.as_ref().or_else(|| self.record.registered_stats()).expect("observation has an owner")
    }
}
#[derive(Clone, Copy)]
struct Active {''')
change('stats: registry.diagnostics.clone(),','''separate: (!record.registered_stats().is_some_and(|s| Arc::ptr_eq(s,&registry.diagnostics)))
             .then(||registry.diagnostics.clone()),''')
s=s.replace('context.stats.', 'context.stats().')
change('''context
                .stats
                .monitors''','''context
                .stats()
                .monitors''')
p.write_text(s+'\n'+Path('limits.rs').read_text())
