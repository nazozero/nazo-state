"""Only the separate unit-test crates are instrumented. No change to release inputs."""
from pathlib import Path
import sys
dst=Path(sys.argv[1])/'crates/nazo-state-server/src'
def edit(name, anchor, idx):
    p=dst/(name+'.rs')
    s=p.read_text()
    assert s.count(anchor)==1,anchor
    p.write_text(s.replace(anchor,anchor+f'\n    #[cfg(test)] crate::diagnostics::h_mark({idx});'))
edit('diagnostics',"pub(crate) fn start(args: Args<'_>) -> Self {",0)
edit('diagnostics','    pub(crate) fn finish(mut self, args: Args<\'_>, reply: &[u8], extra_bytes: usize) {',2)
edit('diagnostics','    fn report(&self, args: Args<\'_>, reply: &[u8], extra_bytes: usize, duration: Duration) {',3)
edit('diagnostics','    fn reject(&self, args: Args<\'_>, reply: &[u8]) {',4)
edit('commands/metadata',"pub(crate) fn resolve(args: Args<'_>) -> Option<(usize, &'static Metadata)> {",5)
edit('diagnostics','    pub(crate) fn cancel(mut self) {',6)
edit('command_clock','pub(crate) fn ensure() -> Option<CommandClock> {',7)
p=dst/'diagnostics.rs'
s=p.read_text()
needle='        if enabled {\n            ACTIVE.set(Some(Active {'
assert s.count(needle)==1
s=s.replace(needle,'        if enabled {\n            #[cfg(test)] crate::diagnostics::h_mark(1);\n            ACTIVE.set(Some(Active {')
p.write_text(s+'\n'+Path('check-entry.rs').read_text())
