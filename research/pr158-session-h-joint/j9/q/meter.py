"""Create a measurement-only scope attribution build. No diagnostic switches in product."""
from pathlib import Path
import sys
base=Path(sys.argv[1])/'crates/nazo-state-server/src'
p=base/'diagnostics.rs'
s=p.read_text()
def replace(src,dst):
    global s
    assert s.count(src)==1,src
    s=s.replace(src,dst)
replace('pub(crate) struct Stats {','''pub(crate) struct Stats {
    audit: u8,''')
replace('let off_cpu = o.off_cpu;', '''let audit = match std::env::var("H158_OBS").as_deref() {
            Ok("all" | "dup") | Err(_) => 0u8,
            Ok("noCPU") => 1,                 // suppress only scope CPU sample
            Ok("noHist") => 2,                // also suppress histogram
            Ok("noStats") => 3,               // also suppress Stats::record
            Ok("noProbe") => 4,               // also suppress command probe lifetime
            Ok("noScope") => 5,               // also suppress outer diagnostics handles
            Ok("flag") => 6,                  // histogram alone off, CPU on
            _ => panic!("unknown H158_OBS"),
        };
        let off_cpu = o.off_cpu && matches!(audit, 0 | 6);''')
replace('monitors: Default::default(),','audit, monitors: Default::default(),')
replace('tracking: AtomicBool::new(o.tracking),','tracking: AtomicBool::new(o.tracking && matches!(audit,0 | 1)),')
replace('    let next = Context {','''    if matches!(registry.diagnostics.audit,5) {
        return Scope { previous: CONTEXT.take(), active: ACTIVE.replace(None), thread: Default::default() };
    }
    let next = Context {''')
replace('&& CONTEXT.with(|s| s.borrow().is_some());','&& CONTEXT.with(|s| s.borrow().as_ref().is_some_and(|c|c.stats.audit != 4));')
replace('                    context.stats.record(','''                    if context.stats.audit == 3 {return;}
                    context.stats.record(''')
p.write_text(s)
