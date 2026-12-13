"""Standalone change on PR e7113e8e. Choice made before either release build."""
from pathlib import Path
import sys
a=sys.argv[1]
assert a in ('burst','owner','stamp')
src=Path('solo/crates/nazo-state-server/src')
def edit(old,new,n=1):
    global s
    assert s.count(old)==n,old
    s=s.replace(old,new)

p=src/'diagnostics/cpu.rs'
s=p.read_text().rstrip()+'\n\n'+Path('window.rs').read_text()
edit('//! CPU checkpoints for slow commands; ordinary commands read no OS counters.','//! CPU checkpoints for slow-command estimates.')
edit('pub(super) struct Window','pub(crate) struct Window')
if a!='burst':
    edit('        let owner = std::thread::current().id();','''        // current() clones a Thread handle. Only its immutable ID is needed.
        thread_local! {
            static ID: std::thread::ThreadId = std::thread::current().id();
        }
        let owner = ID.with(|id| *id);''')
if a=='stamp':
    edit('fn start(&mut self, enabled: bool)', 'fn start(&mut self, enabled: bool, now: std::time::Instant)',2)
    edit('now: std::time::Instant) -> Option<Sample> {\n        enabled.then(sample)', '_now: std::time::Instant) -> Option<Sample> {\n        enabled.then(sample)')
    edit('self.at(std::time::Instant::now(), sample)','self.at(now, sample)')
    edit('a.start(false)','a.start(false, t)')
p.write_text(s)

p=src/'diagnostics.rs'
s=p.read_text()
edit('mod cpu;', 'mod cpu;\npub(super) use cpu::Window;')
args=s[s.index('pub(crate) fn enter(')+len('pub(crate) fn enter('):s.index(') -> Scope {\n    let next = Context {')]
begin=s.index('        cpu: Cell::new(\n            registry')
end=s.index('\n    };',begin)
edit(s[begin:end], '        cpu: Cell::new(start(&registry.diagnostics)),')
intro='''    enter_with(
        registry,
        record,
        #[cfg(feature = "cluster")]
        cluster,
        |stats| stats.cpu_tracking.load(Relaxed).then(cpu::sample).flatten(),
    )
}

'''
if a=='stamp':
    intro+='''pub(super) fn enter_embedded(waiters: &crate::session::Waiters, record: &Arc<Record>) -> Scope {
    enter_with(
        &waiters.clients,
        record,
        #[cfg(feature = "cluster")]
        &waiters.cluster,
        |_| None,
    )
}

impl Window {
    // Use the maintenance timestamp after admission. Keep the slow-command
    // latency interval separate from this thread CPU estimate.
    pub(super) fn cpu_at(&mut self, now: Instant) {
        CONTEXT.with_borrow(|context| {
            if let Some(context) = context {
                let enabled = context.stats.cpu_tracking.load(Relaxed);
                context.cpu.set(self.start(enabled, now));
            }
        });
    }
}

'''
else:
    intro+='''impl Window {
    pub(super) fn enter(&mut self, waiters: &crate::session::Waiters, record: &Arc<Record>) -> Scope {
        enter_with(
            &waiters.clients,
            record,
            #[cfg(feature = "cluster")]
            &waiters.cluster,
            |stats| self.start(stats.cpu_tracking.load(Relaxed)),
        )
    }
}

'''
edit('    let next = Context {',intro+'fn enter_with('+args+'''    start: impl FnOnce(&Stats) -> Option<cpu::Sample>,
) -> Scope {
    let next = Context {''')
p.write_text(s)

p=src/'embedded.rs'
s=p.read_text()
mark='/// MULTI and negotiated RESP version. The host selects its own calling threads.'
edit(mark,mark+'''
///
/// On Linux and Android the slow log can reuse a CPU start less than 8 µs old
/// on this connection and calling thread. Prior work can count towards that
/// estimate and affect off-CPU classification near the 10 ms boundary.
/// Timing, slow-log admission and command totals remain per command.''')
edit('            closed: false,','            closed: false,\n            cpu: Default::default(),')
edit('    closed: bool,\n}', '    closed: bool,\n    cpu: crate::diagnostics::Window,\n}')
edit('                &mut self.closed,','                &mut self.closed,\n                &mut self.cpu,',3)
signature='    closed: &mut bool,\n) -> io::Result<Vec<u8>> {'
assert s.count(signature)==2
s=s.replace(signature,'    closed: &mut bool,\n    cpu: &mut crate::diagnostics::Window,\n) -> io::Result<Vec<u8>> {', 2 if a=='stamp' else 1)
call='crate::diagnostics::enter_embedded' if a=='stamp' else 'cpu.enter'
edit('''    let _diagnostics = crate::diagnostics::enter(
        &delivery.waiters.clients,
        &session.record,
        #[cfg(feature = "cluster")]
        &delivery.waiters.cluster,
    );''', '    let _diagnostics = '+call+'(delivery.waiters, &session.record);')
if a=='stamp':
    edit('dispatch_inner(db, args, session, delivery, closed);','dispatch_inner(db, args, session, delivery, closed, cpu);')
    edit('''    if !waiters.clients.script_active() {
        let elapsed = delivery.waiters.clients.tick(std::time::Instant::now());''','''    let now = std::time::Instant::now();
    cpu.cpu_at(now);
    if !waiters.clients.script_active() {
        let elapsed = delivery.waiters.clients.tick(now);''')
p.write_text(s)
