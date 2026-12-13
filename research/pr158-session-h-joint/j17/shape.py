"""Change the scope construction only. No sampling/disabled build."""
from pathlib import Path
import sys
a=sys.argv[1]
assert a in ('seam','relay')
p=Path(a)/'crates/nazo-state-server/src'
def sub(s,old,new):
    assert s.count(old)==1,(old,s.count(old))
    return s.replace(old,new)
d=p/'diagnostics.rs'
s=d.read_text()
if a=='seam':
    s=sub(s,'\nfn begin(', '\n#[inline(always)]\nfn begin(')
    d.write_text(s)
    sys.exit()
s=sub(s,'client::{Record, Registry},','client::Record,')
s=sub(s,'pub(crate) fn enter(\n    registry: &Registry,','''#[cfg(any(feature="replication",all(feature="cluster",any(feature="search",feature="timeseries"))))]
pub(crate) fn enter(
    registry: &crate::client::Registry,''')
s=sub(s,'// An embedded connection stays on the same registry but may move between\n// threads. Hand back just the instance handle, never a clock sample or the','// Each reactor or embedded handle belongs to exactly one instance.\n// Hand back just the instance handle, never a clock sample or the')
s=sub(s,'        let scope = begin(','        debug_assert!(Arc::ptr_eq(&stats,&waiters.clients.diagnostics));\n        let scope = begin(')
d.write_text(s)
l=p/'lib.rs'
s=l.read_text()
start=s.index('    fn step_with_session<')
stop=s.index('    ) -> io::Result<bool> {',start)
sig=s[start:stop]
s=s[:start]+'    #[cfg(any(test, feature="lua"))]\n'+sig+'''    ) -> io::Result<bool> {
        self.step_bound(db,events,exclusive,delivery,slot,&mut Default::default())
    }
'''+sig.replace('fn step_with_session','fn step_bound')+'''        observer:&mut diagnostics::Binding,
'''+s[stop:]
s=sub(s,'''        let _diagnostics = diagnostics::enter(
            &delivery.waiters.clients,
            &record,
            #[cfg(feature = "cluster")]
            &delivery.waiters.cluster,
        );''','''        let _diagnostics = observer.enter(delivery.waiters,&record);''')
l.write_text(s)
r=p/'reactor.rs'
s=r.read_text()
s=sub(s,'    let mut pubsub = session::Delivery::new(broker, waiters);','    let mut pubsub = session::Delivery::new(broker, waiters);\n    let mut observer=crate::diagnostics::Binding::default();')
s=sub(s,'peer.step_with_session(db, mask, exclusive, &mut pubsub, index)','peer.step_bound(db, mask, exclusive, &mut pubsub, index,&mut observer)')
r.write_text(s)
