"""Bind just the shared counter handle or also the private client on embedded turns."""
from pathlib import Path
import sys
a=sys.argv[1]
src=Path(a)/'crates/nazo-state-server/src'
def subst(s,x,y,n=1):
    assert s.count(x)==n,(x,s.count(x))
    return s.replace(x,y)
pair=a=='local'
assert a in ('carry','local','joined')
p=src/'diagnostics.rs'
s=p.read_text()
i=s.index('    let next = Context {')
j=s.index('/// Engine dispatch',i)
start=s[i:j]
start=subst(start,'        stats: registry.diagnostics.clone(),','        stats,')
start=subst(start,'        record: record.clone(),','        record,')
start=start[:start.index('        cpu: Cell::new(')]+'''        cpu: Cell::new(cpu),'''+start[start.index('\n    };'):]
extra="""    begin(registry.diagnostics.clone(),record.clone(),#[cfg(feature="cluster")]cluster)
}

fn begin(
    stats:Arc<Stats>,
    record:Arc<Record>,
    #[cfg(feature="cluster")] cluster:&Option<Arc<crate::cluster::Cluster>>,
)->Scope{
    let cpu=stats.cpu_tracking.load(Relaxed).then(cpu::sample).flatten();
"""+start+"""// An embedded connection stays on the same registry but may move between
// threads. Hand back just the instance handle, never a clock sample or the
// caller's command state. The inner Scope then restores the enclosing turn.
#[derive(Default)]
pub(super) struct Binding(Option<Arc<Stats>>);
impl Binding {
    pub(super) fn enter<'a>(&'a mut self,waiters:&crate::session::Waiters,record:&Arc<Record>)->impl Drop + use<'a>{
        struct Turn<'a>{binding:&'a mut Binding,_scope:Scope}
        impl Drop for Turn<'_>{
            fn drop(&mut self){
                self.binding.0=CONTEXT.take().map(|c|c.stats);
            }
        }
        let stats=self.0.take().unwrap_or_else(||waiters.clients.diagnostics.clone());
        let scope=begin(stats,record.clone(),#[cfg(feature="cluster")] &waiters.cluster);
        Turn{binding:self,_scope:scope}
    }
}

"""
if pair:
    extra=extra.replace('just the instance handle','the instance and client handles').replace('Binding(Option<Arc<Stats>>);','Binding(Option<(Arc<Stats>,Arc<Record>)>);').replace('map(|c|c.stats)','map(|c|(c.stats,c.record))').replace('let stats=self.0.take().unwrap_or_else(||waiters.clients.diagnostics.clone());','let (stats,record)=self.0.take().unwrap_or_else(||(waiters.clients.diagnostics.clone(),record.clone()));').replace('let scope=begin(stats,record.clone(),','let scope=begin(stats,record,')
p.write_text(s[:i]+extra+s[j:])
p=src/'embedded.rs'
s=p.read_text()
s=subst(s,'            session,\n            closed: false,','            session,\n            observer: Default::default(),\n            closed: false,')
s=subst(s,'    session: Session,\n    closed: bool,','    session: Session,\n    observer: crate::diagnostics::Binding,\n    closed: bool,')
s=subst(s,'        match self.store {','        let _diagnostics=self.observer.enter(self.delivery.waiters, &self.session.record);\n        match self.store {')
s=s[:s.index('    let _diagnostics = crate::diagnostics::enter(')]+s[s.index('    delivery.waiters.memory.initialize'):]
p.write_text(s)
