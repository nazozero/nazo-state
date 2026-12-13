"""Shorten materialization of immutable values. A prior second never writes a slot."""
from pathlib import Path
import sys
variant=sys.argv[1]
assert variant in ('view','batch','touch')
root=Path(variant)/'src/byte_memory'
def sub(s,x,y,n=1):
    assert s.count(x)==n,(x,s.count(x),n)
    return s.replace(x,y)
hint=variant in ('batch','touch')
def lookup(s,compact):
    clock='time, ' if compact else ''
    access='access.observe_read(i, recent)' if hint else 'access.observe(i)'
    before=f"""        if self.access.is_some() {{
            return self
                .find(h, k)
                .and_then(|i| self.entry(i, {clock}now))
                .map(|row| row.value);
        }}"""
    after=f"""        if let Some(access) = &self.access {{
            let i = self.find(h,k)?;
            let row = self.rows.get_bucket(i).unwrap().entry({clock}now)?;
            {access};
            return Some(row.value);
        }}"""
    return sub(s,before,after)
p=root/'table.rs'
s=lookup(p.read_text(),False)
if hint:
    s=sub(s,'fn lookup(&self, h: u64, k: &[u8], now: impl FnOnce() -> Instant)', 'fn lookup(&self,h:u64,k:&[u8],now:impl FnOnce()->Instant, recent:Option<&mut u32>)')
    s=sub(s,'.lookup(h, k, Instant::now)', '.lookup(h,k,Instant::now,None)',2)
    i=s.index('    pub(crate) fn read_at(')
    j=s.index('    pub(super) fn upsert(',i)
    part=s[i:j]
    sig=part[:part.index('        if k.len()')]
    part=sig.replace('mut now','now')+"""        self.read_observed(h,k,now,None)
    }
    #[inline]
"""+sig.replace('pub(crate) fn read_at','pub(super) fn read_observed').replace('    ) -> Option<&[u8]>', '        mut recent:Option<&mut u32>,\n    ) -> Option<&[u8]>')+part[len(sig):]
    part=sub(part,'.lookup(h, k, &mut now)', '.lookup(h,k,&mut now,recent.as_deref_mut())')
    part=sub(part,'.lookup(h, k, now)', '.lookup(h,k,now,recent)',4)
    s=s[:i]+part+s[j:]
p.write_text(s)
p=root/'table/compact.rs'
s=lookup(p.read_text(),True)
if hint:
    i=s.index('    fn lookup(')
    j=s.index('    fn put(',i)
    part=sub(s[i:j],'now: impl FnOnce() -> Instant,','now:impl FnOnce()->Instant,recent:Option<&mut u32>,')
    s=s[:i]+part+s[j:]
    s=sub(s,'pub(super) fn lookup(&self, h: u64, k: &[u8], now: impl FnOnce() -> Instant)', 'pub(super) fn lookup(&self,h:u64,k:&[u8],now:impl FnOnce()->Instant,recent:Option<&mut u32>)')
    s=sub(s,'b.lookup(h,k,&self.time,now)','b.lookup(h,k,&self.time,now,recent)')
p.write_text(s)
if not hint:sys.exit()
p=root/'read.rs'
s=p.read_text()
i=s.index('    fn snapshot_value')
j=s.index('    fn reclaimed_snapshot',i)
part=s[i:j]
part=sub(part,'        expired: &mut bool,','        expired: &mut bool,\n        recent:&mut u32,')
part=sub(part,'table.read_at(hash, key, &mut *now)','table.read_observed(hash,key,&mut *now,Some(recent))')
part=sub(part,'let mut expired = false;', 'let mut expired = false;\n        let mut recent=u32::MAX;',3)
part=sub(part,'&mut expired)', '&mut expired,&mut recent)',4)
part=sub(part,'                &mut expired,\n','                &mut expired,\n                &mut recent,\n')
p.write_text(s[:i]+part+s[j:])
p=root/'access.rs'
s=p.read_text()
s=sub(s,'    fn touch(&self, index: usize, write: bool) {','''    #[inline]
    pub(super) fn observe_read(&self, index:usize,recent:Option<&mut u32>){
        if CAPTURE.get()==0{
            self.settings.record(&self.words[index],false,recent);
        }
    }
    fn touch(&self, index: usize, write: bool) {''')
s=sub(s,'    fn touch(&self, slot: &AtomicU32, write: bool) {','''    #[inline]
    fn touch(&self, slot: &AtomicU32, write: bool) {
        self.record(slot,write,None)
    }
    fn record(&self,slot:&AtomicU32,write:bool,mut recent:Option<&mut u32>){''')
s=sub(s,'''                let now = seconds();
                (old >> 8 != now)''','''                // A single borrowed snapshot already holds all read guards.
                // An existing stamp can match its second. Never write a cached
                // second: refresh after the word load on changes and retries.
                if let Some(last)=recent.as_deref() && *last==old>>8{return None;}
                let now = seconds();
                if let Some(last)=recent.as_deref_mut(){*last=now;}
                (old >> 8 != now)''')
if variant=='touch':
    # Keep the single lookup code compiled with the same None specialization.
    s=sub(s,'    fn record(&self,slot:&AtomicU32','    #[inline(always)]\n    fn record(&self,slot:&AtomicU32')
p.write_text(s)
