"""Count selected call sites in a debug-only copy. No marker in any timing arm."""
from pathlib import Path
import sys
base = Path(sys.argv[1])
items = [
    ('mod.rs','edit','let located = guard.locate_update(h, key);'),
    ('table.rs','state','pub(super) fn memory_usage(&self) -> super::MemoryUsage {'),
    ('table.rs','capture','fn capture_access(&self, bucket: Option<Bucket>) -> Option<u32> {'),
    ('table.rs','finish','pub(super) fn finish_access_at(&self, bucket: Bucket, word: u32, logical: bool) {'),
    ('table.rs','touch','pub(super) fn touch(&mut self, _key: &[u8]) {'),
    ('table.rs','find','pub(super) fn find(&self, h: u64, k: &[u8]) -> Option<Bucket> {'),
    ('table/compact.rs','short_find','pub(super) fn find(&self, h: u64, k: &[u8]) -> Option<usize> {'),
    ('table/compact.rs','physical','pub(super) fn physical_entry(&self, i: usize) -> EntryRef<\'_, [u8]> {'),
    ('usage.rs','resize','fn resize(&self, before: usize, after: usize) {'),
    ('usage.rs','tracked','pub(super) fn track(self) -> TableWrite<\'a> {'),
]
for pos,(name,_,hit) in enumerate(items):
    p=base/'src/byte_memory'/name
    s=p.read_text()
    assert s.count(hit)==1,(hit,s.count(hit))
    p.write_text(s.replace(hit,hit+f'\n        crate::probe_record_h({pos});'))
lib=base/'src/lib.rs'
lib.write_text(lib.read_text()+'''
#[doc(hidden)]
static H_PROBE: [std::sync::atomic::AtomicUsize; 10] = [const{std::sync::atomic::AtomicUsize::new(0)};10];
fn probe_record_h(i:usize) { H_PROBE[i].fetch_add(1,std::sync::atomic::Ordering::Relaxed); }
#[doc(hidden)]
pub fn probe_dump_h() {
    let vals=H_PROBE.each_ref().map(|n|n.swap(0,std::sync::atomic::Ordering::Relaxed));
    eprintln!("H35 {:?}", vals);
}
''')
p=base/'crates/nazo-state-server/src/memory_controls.rs'
s=p.read_text()
hit='pub(crate) fn info(&self, db: &impl Engine) -> io::Result<String> {'
assert s.count(hit)==1
p.write_text(s.replace(hit,hit+'\n        nazo_state::probe_dump_h();'))
Path('fields.txt').write_text(' '.join(t[1] for t in items)+'\n')
