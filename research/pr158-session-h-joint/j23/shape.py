"""Apply one named change to J22 sources. No timing features or mode switches."""
from pathlib import Path
import sys
a=sys.argv[1]
assert a in ('owner','stamp')
src=Path(a)/'crates/nazo-state-server/src'
def edit(old,new,n=1):
    global s
    assert s.count(old)==n,old
    s=s.replace(old,new)
p=src/'diagnostics/cpu.rs'
s=p.read_text()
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
if a=='owner':sys.exit()
p=src/'diagnostics.rs'
s=p.read_text()
edit('|enabled| enabled.then(cpu::sample).flatten(),','registry.diagnostics.cpu_tracking.load(Relaxed).then(cpu::sample).flatten(),')
edit('    start: impl FnOnce(bool) -> Option<cpu::Sample>,','    cpu: Option<cpu::Sample>,')
edit('    let cpu = start(stats.cpu_tracking.load(Relaxed));\n','')
old=s[s.index('        struct Turn<'):s.index('        let stats = self\n')]
edit(old,'')
edit(") -> impl Drop + use<'a> {",") -> Turn<'a> {")
edit('impl Binding {',old+'''
impl Turn<'_> {
    // Admission can wait. Use the post-admission maintenance timestamp and
    // keep the per-command latency interval separate from this estimate.
    pub(super) fn cpu_at(&mut self, now: Instant) {
        CONTEXT.with_borrow(|context| {
            if let Some(context) = context {
                let enabled = context.stats.cpu_tracking.load(Relaxed);
                context.cpu.set(self.binding.1.start(enabled, now));
            }
        });
    }
}

impl Binding {''')
edit('        struct Turn<','pub(super) struct Turn<')
edit('|enabled| self.1.start(enabled),','None,')
p.write_text(s)
p=src/'embedded.rs'
s=p.read_text()
edit('let _diagnostics = self','let mut turn = self')
edit('                &mut self.closed,','                &mut self.closed,\n                &mut turn,',3)
edit('    closed: &mut bool,\n) -> io::Result<Vec<u8>> {','    closed: &mut bool,\n    turn: &mut crate::diagnostics::Turn<\'_>,\n) -> io::Result<Vec<u8>> {',2)
edit('dispatch_inner(db, args, session, delivery, closed);','dispatch_inner(db, args, session, delivery, closed, turn);')
edit('''    if !waiters.clients.script_active() {
        let elapsed = delivery.waiters.clients.tick(std::time::Instant::now());''','''    let now = std::time::Instant::now();
    turn.cpu_at(now);
    if !waiters.clients.script_active() {
        let elapsed = delivery.waiters.clients.tick(now);''')
p.write_text(s)
