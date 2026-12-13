"""Each arm derives from J32 near. No change to keys, row owners, locks or accounting."""
import sys
from pathlib import Path
arm=sys.argv[1]
assert arm in ('away','book','first')
d=Path(arm)/'src/byte_memory'
p=d/'table/compact.rs'
s=p.read_text()
if arm=='away':
    old="""    access: Option<Box<Access>>,
    rows: HashTable<Item<B>>,
    deadline_bucket: usize,"""
    new="""    deadline_bucket: usize,
    rows: HashTable<Item<B>>,
    access: Option<Box<Access>>,"""
    assert s.count(old)==1
    s=s.replace(old,new)
else:
    # Ownership of allocation information follows the compact index itself.
    # All moves already have a mutable reference to this directory.
    s=s.replace('struct Deadlines {','#[repr(C)]\nstruct Deadlines {')
    s=s.replace('    allocated: super::Footprint,\n','').replace('            allocated: super::Footprint::default(),\n','')
    s=s.replace('    slots: Vec<DeadlineSlot>,','    allocated: super::Footprint,\n    slots: Vec<DeadlineSlot>,')
    s=s.replace('            slots: Vec::new(),','            allocated: super::Footprint::default(),\n            slots: Vec::new(),')
    s=s.replace('#[repr(C)]\nstruct Bank<','struct Bank<')
    i=s.index('impl<B: Body> Bank<B>')
    j=s.index('pub(super) struct Compact {')
    s=s[:i]+s[i:j].replace('self.allocated','time.allocated')+s[j:].replace('bank.allocated','self.time.allocated')
    s=s.replace('    width: Width,\n    time: Deadlines,','    time: Deadlines,\n    width: Width,')
    s=s.replace('Deadlines','Directory').replace('OverflowDirectory','OverflowDeadlines')
    if arm=='book':
        u=d/'usage.rs'
        t=u.read_text()
        pair='    totals: Account,\n    inner: RwLock<Table>,'
        assert t.count(pair)==1
        u.write_text(t.replace(pair,'    inner: RwLock<Table>,\n    totals: Account,'))
p.write_text(s)
