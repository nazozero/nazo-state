"""Only count exact diagnostic calls. Never link this code into any measured server."""
from pathlib import Path
root=Path('meter/crates/nazo-state-server/src')
p=root/'resp.rs'
s=p.read_text()
fields=['construction','index_zero','other_index','count','header','tail']
for needle,expr in [
    ("pub(super) fn from_spans(bytes: &'a [u8], spans: &'a [(usize, usize)]) -> Self {",'0'),
    ("pub fn get(self, index: usize) -> Option<&'a [u8]> {",'1 + usize::from(index!=0)'),
    ('pub fn len(self) -> usize {','3'),
    ("fn header(buf: &[u8], cursor: usize, marker: u8) -> Result<Option<(usize, usize)>, &'static str> {",'4'),
    ("pub fn tail(self, start: usize) -> impl ExactSizeIterator<Item = &'a [u8]> + Clone {",'5')]:
    assert s.count(needle)==1
    s=s.replace(needle,needle+'\n        FIELDS['+expr+'].fetch_add(1,std::sync::atomic::Ordering::Relaxed);')
s+="""
static FIELDS:[std::sync::atomic::AtomicUsize;6]=[const{std::sync::atomic::AtomicUsize::new(0)};6];
pub(crate) fn measurement_boundary() {
 let v=FIELDS.each_ref().map(|n|n.swap(0,std::sync::atomic::Ordering::Relaxed));
 eprintln!("H39 {:?}",v);
}
"""
p.write_text(s)
p=root/'memory_controls.rs'
s=p.read_text()
needle='pub(crate) fn info(&self, db: &impl Engine) -> io::Result<String> {'
assert s.count(needle)==1
p.write_text(s.replace(needle,needle+'\n        crate::resp::measurement_boundary();'))
Path('fields.txt').write_text(" ".join(fields)+"\n")
