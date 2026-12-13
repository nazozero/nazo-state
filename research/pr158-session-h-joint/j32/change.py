"""One axis: which existing fields are placed with the lock. No algorithm changes."""
from pathlib import Path
import sys
arm=sys.argv[1]
assert arm in ('side','near')
d=Path(arm)/'src/byte_memory'
p=d/'table.rs'
s=p.read_text()
i=s.index('pub(crate) struct Table<L: LongStorage')
j=s.index('\n}',i)
old=s[i:j]
if arm=='side':
    # Keep lookup rows separate from the lock. Only the pre-existing deadline
    # and mutation notification state precede the compact bank.
    fields=old.splitlines()
    assert len(fields)==10
    assert 'short:' in fields[1] and 'long:' in fields[6] and 'signals:' in fields[7]
    new='\n'.join([fields[0]]+fields[3:6]+fields[7:]+fields[1:3]+[fields[6]])
else:
    # Bring published accounting and the corresponding bank sum together.
    new=old
p.write_text(s[:i]+'#[repr(C)]\n'+new+s[j:])
if arm=='near':
    p=d/'table/compact.rs'
    s=p.read_text()
    for b in ['struct Bank<B: Body> {','pub(super) struct Compact {']:
        assert s.count(b)==1
        s=s.replace(b,'#[repr(C)]\n'+b)
    p.write_text(s)
