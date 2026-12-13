import sys
from pathlib import Path
root=Path(sys.argv[1])/'src/byte_memory'
arm=sys.argv[1]
assert arm in ('local','slim','skip','bare')
p=root/'table/compact.rs'
s=p.read_text()
before="""        if old == v.len() {
            row.body.value_mut().copy_from_slice(v);
        } else {
            let before = row.body.footprint();"""
assert s.count(before)==1
if arm!='local':
    after="""        if old == v.len() {
            row.body.value_mut().copy_from_slice(v);
        } else if REUSE {
            // Reusing the body can change length but not the allocation.
            row.body.overwrite(v);
            self.allocated.payload = self.allocated.payload - old + v.len();
        } else {
            let before = row.body.footprint();"""
    if arm=='bare':
        after=after.replace('            self.allocated.payload = self.allocated.payload - old + v.len();','            // Broken control: omits row accounting.')
    p.write_text(s.replace(before,after))
p=root/'usage.rs'
s=p.read_text()
if arm in ('skip','bare'):
    before="""                    if prev != val.len() {
                        pending.totals.resize(prev, val.len());
                    }"""
    assert s.count(before)==1
    p.write_text(s.replace(before,"                    let _ = prev; // Broken control: omits publication."))
