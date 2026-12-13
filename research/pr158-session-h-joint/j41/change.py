from pathlib import Path
p=Path('focus/crates/nazo-state-server/src/resp.rs')
s=p.read_text()
for k in ['at','get']:
    needle='    #[inline]\n    pub fn '+k+'(self, index: usize)'
    assert s.count(needle)==1
    s=s.replace(needle,needle.replace('[inline]','[inline(always)]'))
p.write_text(s)
