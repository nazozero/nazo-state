"""Two independent changes to diagnostics.rs on the unmodified PR. No runtime switches."""
from pathlib import Path
import sys
arm=sys.argv[1]
assert arm in ('span','hint','both')
p=Path(arm)/'crates/nazo-state-server/src/diagnostics.rs'
s=p.read_text()
def edit(old,new):
    global s
    assert s.count(old)==1,old
    s=s.replace(old,new)
if arm in ('span','both'):
    first=s.index('pub(crate) struct Probe {')
    last=s.index('    pub(crate) fn location(',first)
    s=s[:first]+'''pub(crate) struct Probe(Option<Measurement>);
struct Measurement {
    start: Instant,
    previous: Option<Active>,
    cpu: Option<cpu::Sample>,
    thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Probe {
    #[inline]
    pub(crate) fn start(args: Args<'_>) -> Self {
        let verb=args.at(0);
        let key = (verb.as_ptr() as usize, args.len());
        let previous = ACTIVE.get();
        if previous.is_some_and(|parent| parent.key==key) {
            return Self(None);
        }
        let Some(cpu) = CONTEXT.with_borrow(|s| s.as_ref().map(|context| context.cpu.get())) else {
            return Self(None);
        };
        ACTIVE.set(Some(Active {
            key,
            transaction: verb.eq_ignore_ascii_case(b"EXEC"),
            rejected: false,
            database: None,
            script: false,
            #[cfg(feature = "lua")]
            reply_errors: 0,
        }));
        Self(Some(Measurement { start:Instant::now(),previous,cpu,thread:Default::default() }))
    }
'''+s[last:]
    first=s.index('    pub(crate) fn finish(mut self,')
    last=s.index('    fn report(&self,',first)
    s=s[:first]+'''    pub(crate) fn finish(self, args:Args<'_>,reply:&[u8],extra_bytes:usize){
        if let Some(m)=self.0{
            m.report(args,reply,extra_bytes,m.start.elapsed());
        }
    }
    pub(crate) fn cancel(self) {}
}
impl Measurement {
'''+s[last:]
    edit('                        self.hot,','                        self.previous.is_none_or(|parent| parent.transaction),')
    first=s.index('        ACTIVE.set(self.previous);',s.index('    fn report(&self,'))
    last=s.index('pub(crate) struct Children',first)
    s=s[:first]+'''    }
}
impl Drop for Measurement {
    fn drop(&mut self) {
        ACTIVE.set(self.previous);
    }
}
'''+s[last:]
if arm in ('hint','both'):
    edit("""    let (index, metadata) = crate::commands::metadata::resolve(args)?;
    // A bare parent""","""    // A hint never carries client or server state. Check the active catalog
    // and the complete verb. A family always needs its subcommand resolved.
    thread_local! {static LAST:Cell<u16>=const {Cell::new(u16::MAX)};}
    let index=usize::from(LAST.get());
    if names().get(index).is_some_and(|entry|!entry.family && entry.lookup.as_bytes().eq_ignore_ascii_case(args.at(0))){
        return Some(index);
    }
    let (index,metadata)=crate::commands::metadata::resolve(args)?;
    if !metadata.family {
        // build.rs requires command indices strictly below u16::MAX.
        LAST.set(index as u16);
    }
    // A bare parent""")
p.write_text(s)
