"""Create the incremental candidate from an independently receipted H43 tree."""
from pathlib import Path
src=Path('retired/crates/nazo-state-server/src')
def update(name,edits):
    p=src/name
    s=p.read_text()
    for x,y in edits:
        assert s.count(x)==1,x
        s=s.replace(x,y)
    p.write_text(s)
update('client.rs',[
('''#[derive(Default)]
pub(crate) struct Registry {''','''type Clients = Arc<Mutex<BTreeMap<i64, Weak<Record>>>>;

// Only the cold index and the record survive until deregistration. Neither
// the backing store nor the borrowed runtime needs to outlive the last call.
pub(super) struct EmbeddedSlot {
    clients: Clients,
    record: Arc<Record>,
}

impl Drop for EmbeddedSlot {
    fn drop(&mut self) {
        let record = &self.record;
        if record.monitor.load(Ordering::Acquire)
            && let Some(stats) = record.registered_stats()
        {
            stats.monitors.disable(record);
        }
        // Session teardown has already disconnected this client. A concurrent
        // management scan may have removed the entry first.
        if let Ok(mut clients) = self.clients.lock()
            && let std::collections::btree_map::Entry::Occupied(entry) = clients.entry(record.id)
            && std::ptr::eq(entry.get().as_ptr(), Arc::as_ptr(record))
            && !record.executing.load(Ordering::SeqCst)
        {
            entry.remove();
        }
    }
}

#[derive(Default)]
pub(crate) struct Registry {'''),
('    clients: Mutex<BTreeMap<i64, Weak<Record>>>,','    clients: Clients,'),
('    pub(crate) fn register(&self, record: &Arc<Record>) {','''    pub(super) fn register_embedded(&self, record: &Arc<Record>) -> EmbeddedSlot {
        self.register(record);
        EmbeddedSlot { clients: self.clients.clone(), record: record.clone() }
    }
    pub(crate) fn register(&self, record: &Arc<Record>) {''')])
update('embedded.rs',[
('        self.waiters.clients.register(&session.record);','        let slot = self.waiters.clients.register_embedded(&session.record);'),
('            session,\n            closed: false,','            session,\n            _slot: slot,\n            closed: false,'),
('    session: Session,\n    closed: bool,','    session: Session,\n    // Drop after Session has released its tracking and transport.\n    _slot: crate::client::EmbeddedSlot,\n    closed: bool,')])
with (src/'embedded/session_tests.rs').open('a') as f:
    f.write('\n'+Path('retirement.rs').read_text())
