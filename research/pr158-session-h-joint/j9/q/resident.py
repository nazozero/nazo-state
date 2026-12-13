"""One durable service stats handle per existing Delivery. No observer worker."""
from pathlib import Path
import sys
root=Path(sys.argv[1])/'crates/nazo-state-server/src'
def edit(name,text): (root/name).write_bytes(text.encode())
p=root/'diagnostics.rs'
s=p.read_text()
i=s.index('pub(crate) fn enter(\n')
j=s.index('/// Engine dispatch',i)
old=s[i:j]
sig=old[:old.index('    let next = Context {')].replace("registry: &Registry", "registry: &crate::client::Registry")
body=old[old.index('    let next = Context {'):]
body=body.replace('stats: registry.diagnostics.clone(),','stats,')
beg=body.index('        cpu: Cell::new(')
end=body.index('\n    };',beg)
body=body[:beg]+'''        cpu: Cell::new(cpu),'''+body[end:]
new='''#[cfg(feature="replication")]
'''+sig+'''    begin(registry.diagnostics.clone(),record,#[cfg(feature="cluster")]cluster)
}

// Each delivery belongs to one runtime, including when its active client
// changes. Reuse only the registry handle. No client, CPU sample or reply
// survives the turn. On unwind, Scope restores the enclosing context; the
// empty slot is refilled by the next call.
pub(crate) fn observe<'w,T>(
    delivery:&mut crate::session::Delivery<'w>,
    record:&Arc<Record>,
    execute:impl FnOnce(&mut crate::session::Delivery<'w>) -> T,
)->T {
    let stats=delivery.diagnostics.take().unwrap_or_else(||delivery.waiters.clients.diagnostics.clone());
    let _scope=begin(stats,record,#[cfg(feature="cluster")]&delivery.waiters.cluster);
    let result=execute(delivery);
    delivery.diagnostics=CONTEXT.take().map(|c|c.stats);
    result
}

fn begin(
    stats:Arc<Stats>,
    record:&Arc<Record>,
    #[cfg(feature = "cluster")] cluster: &Option<Arc<crate::cluster::Cluster>>,
) -> Scope {
    let cpu=stats.cpu_tracking.load(Relaxed).then(cpu::sample).flatten();
'''+body
s=s[:i]+new+s[j:]
edit('diagnostics.rs',s.replace('client::{Record, Registry}', 'client::Record'))
p=root/'session.rs'
s=p.read_text()
s=s.replace("pub(super) struct Delivery<'a> {","pub(super) struct Delivery<'a> {\n    pub(super) diagnostics: Option<Arc<crate::diagnostics::Stats>>,",1)
s=s.replace('            broker: &waiters.channels,','            broker: &waiters.channels,\n            diagnostics:None,',1)
edit('session.rs',s)
p=root/'embedded.rs'
s=p.read_text()
i=s.index('    let _diagnostics = crate::diagnostics::enter(')
j=s.index('    delivery.waiters.memory.initialize',i)
k=s.index('\n}\nfn dispatch_inner',j)
s=s[:i]+'''    let record=session.record.clone();
    crate::diagnostics::observe(delivery,&record,|delivery| {
'''+s[j:k].replace('session, delivery, closed);','session, delivery, closed, record);')+'''
    })'''+s[k:]
s=s.replace('session, delivery, closed, record);','session, delivery, closed, &record);',1)
i=s.index('fn dispatch_inner<E')
j=s.index(') -> io::Result<Vec<u8>>',i)
s=s[:j]+'''    record:&std::sync::Arc<crate::client::Record>,
'''+s[j:]
s=s.replace('    let record = session.record.clone();\n','',1).replace('            &record,','            record,').replace('tracking.enter(&record,','tracking.enter(record,')
edit('embedded.rs',s)
p=root/'lib.rs'
s=p.read_text()
i=s.index('        let _diagnostics = diagnostics::enter(')
j=s.index('        if events & native_io::ERROR != 0',i)
s=s[:i]+'''        diagnostics::observe(delivery, &record, |delivery| {
            self.step_observed(db,events,exclusive,delivery,slot,&record)
        })
    }
    fn step_observed<E:Engine>(
        &mut self,
        db:&E,
        events:i16,
        exclusive:bool,
        delivery:&mut session::Delivery<'_>,
        slot:usize,
        record:&std::sync::Arc<crate::client::Record>,
    )->io::Result<bool>{
'''+s[j:].replace('                    &record,','                    record,',2).replace('tracking.enter(&record,','tracking.enter(record,',1)
edit('lib.rs',s)
