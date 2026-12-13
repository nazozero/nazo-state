"""Single embedded slow-log CPU intervention on H joint. Keep TCP and duration sources."""
from pathlib import Path
root=Path('burst/crates/nazo-state-server/src')
p=root/'diagnostics.rs'
s=p.read_text()
def edit(old,new):
    global s
    assert s.count(old)==1,old
    s=s.replace(old,new)
edit('''        cluster,
    )
}

fn begin(''','''        cluster,
        |enabled| enabled.then(cpu::sample).flatten(),
    )
}

fn begin(''')
edit('''    #[cfg(feature = "cluster")] cluster: &Option<Arc<crate::cluster::Cluster>>,
) -> Scope {
    let cpu = stats.cpu_tracking.load(Relaxed).then(cpu::sample).flatten();''','''    #[cfg(feature = "cluster")] cluster: &Option<Arc<crate::cluster::Cluster>>,
    start: impl FnOnce(bool) -> Option<cpu::Sample>,
) -> Scope {
    let cpu = start(stats.cpu_tracking.load(Relaxed));''')
edit('''// threads. Hand back just the instance handle, never a clock sample or the
// caller's command state. The inner Scope then restores the enclosing turn.''','''// threads. The scope hands back the instance handle. The embedded CPU
// estimate is confined to this connection and checked against its caller.''')
edit('''pub(super) struct Binding(Option<Arc<Stats>>);''','''pub(super) struct Binding(Option<Arc<Stats>>, cpu::Window);''')
edit('''            &waiters.cluster,
        );''','''            &waiters.cluster,
            |enabled| self.1.start(enabled),
        );''')
p.write_text(s)
p=root/'diagnostics/cpu.rs'
s=p.read_text().replace('//! CPU checkpoints for slow commands; ordinary commands read no OS counters.','//! CPU checkpoints for slow-command estimates.')
p.write_text(s.rstrip()+'\n\n'+Path('clock.rs').read_text())
p=root/'embedded.rs'
s=p.read_text()
mark='/// MULTI and negotiated RESP version. The host selects its own calling threads.'
assert s.count(mark)==1
p.write_text(s.replace(mark,mark+'''
///
/// On Linux and Android the slow log can reuse a CPU start less than 8 µs old
/// on this connection and calling thread. Prior work can count towards that
/// estimate and affect off-CPU classification near the 10 ms boundary.
/// Timing, slow-log admission and command totals remain per command.'''))
