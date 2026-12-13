"""Diagnostic-only transformations of e711. The product has no such option."""
from pathlib import Path
p=Path("full/crates/nazo-state-server/src")
a=p/"diagnostics.rs"
s=a.read_text()
def swap(old,new):
    global s
    assert s.count(old)==1,old
    s=s.replace(old,new)
swap("const STRIPES: usize", """// H J27. A diagnostic ELF only, no change in any product binary.
static CONTROL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static T0: OnceLock<Instant> = OnceLock::new();
pub(super) fn setup_control() {
    let tag=std::env::var("H_FOCUS").unwrap();
    let c=match tag.as_str() {
        "full"|"twin"=>0, "still"=>1,"plain"=>2,"both"=>3,"memo"=>4,
        _=>panic!("unknown experimental arm"),
    };
    CONTROL.store(c, Relaxed);
    T0.set(Instant::now()).unwrap();
}
#[inline]
fn slot_add(slot:&AtomicU64,d:u64,plain:bool){
    if plain {slot.store(slot.load(Relaxed).wrapping_add(d),Relaxed)}
    else {slot.fetch_add(d,Relaxed);}
}
const STRIPES: usize""")
swap("start: enabled.then(Instant::now),", """start: enabled.then(|| if CONTROL.load(Relaxed)&1 == 0 {
 Instant::now()
} else { *T0.get().unwrap() }),""")
swap("self.report(args, reply, extra_bytes, start.elapsed());","""let elapsed=if CONTROL.load(Relaxed)&1 == 0 {start.elapsed()} else {Duration::ZERO};
self.report(args,reply,extra_bytes,elapsed);""")
swap("let c = &stripes[*stripe];\n            c.calls.fetch_add(1, Relaxed);","""let c = &stripes[*stripe];
            let plain=CONTROL.load(Relaxed)&2!=0;
            slot_add(&c.calls,1,plain);""")
swap("c.nanos.fetch_add(nanos, Relaxed);","slot_add(&c.nanos,nanos,plain);")
swap("c.histogram[bucket.min(BUCKETS - 1)].fetch_add(1, Relaxed);","slot_add(&c.histogram[bucket.min(BUCKETS - 1)],1,plain);")
swap("let (index, metadata) = crate::commands::metadata::resolve(args)?;","""thread_local! { static LAST:Cell<usize>=const { Cell::new(usize::MAX) }; }
    let hint=CONTROL.load(Relaxed)==4;
    if hint {
        let prior=LAST.get();
        if let Some(named)=names().get(prior)
           && !named.family
           && args.at(0).eq_ignore_ascii_case(named.lookup.as_bytes()) {
           return Some(prior);
        }
    }
    let (index, metadata) = crate::commands::metadata::resolve(args)?;
    if hint && !metadata.family {LAST.set(index);}""")
a.write_text(s)
a=p/'lib.rs'
s=a.read_text()
swap('pub fn run() -> Result<(), Box<dyn std::error::Error>> {','pub fn run() -> Result<(), Box<dyn std::error::Error>> {\n    diagnostics::setup_control();')
a.write_text(s)

p=Path("tcp/run.py")
s=p.read_text()
swap("env=os.environ.copy()","env=os.environ.copy()\n        env['H_FOCUS']=arm")
p.write_text(s)
