"""Count actual registry slots at quiescent points. Only mutates an independent test tree."""
from pathlib import Path
import sys
label,expect=sys.argv[1:]
assert label in ('anchor','bound','retired') and expect in ('0','8192')
src=Path('probe/crates/nazo-state-server/src')
with (src/'client.rs').open('a') as ff:
    ff.write("""
#[cfg(test)]
impl Registry {
    pub(super) fn h46_slots(&self)->(usize,usize) {
        let m = self.clients.lock().unwrap();
        (m.len(),m.values().filter(|r|r.strong_count()!=0).count())
    }
}
""")
with (src/'embedded/session_tests.rs').open('a') as ff:
    ff.write("""
#[test]
fn h46_slot_lifetime_CONTROL() {
    let store=ByteStore::new(8);
    let runtime=EmbeddedCommands::memory(&store);
    let mut keeper=runtime.connect(RespVersion::Resp2);
    let reg=&runtime.waiters.clients;
    assert_eq!(reg.h46_slots(),(1,1));
    for i in 0..8192 {
        let mut c=runtime.connect(RespVersion::Resp2);
        if i%2==1{assert_eq!(c.command(&[b"PING"]).unwrap(),b"+PONG\\r\\n");}
    }
    let before=reg.h46_slots();
    let data=keeper.command(&[b"CLIENT",b"LIST"]).unwrap();
    assert!(data.starts_with(b"$") && data.windows(3).any(|s|s==b"id="));
    let after=reg.h46_slots();
    let mut monitor=runtime.connect(RespVersion::Resp2);
    assert_eq!(monitor.command(&[b"MONITOR"]).unwrap(),b"+OK\\r\\n");
    assert!(reg.diagnostics.monitors.active());
    drop(monitor);
    let active=reg.diagnostics.monitors.active();
    let response=keeper.command(&[b"PING"]).unwrap();
    assert_eq!(response,b"+PONG\\r\\n");
    drop(keeper);
    let closed=reg.h46_slots();
    println!("H46 CONTROL before={before:?} after={after:?} monitor={active} closed={closed:?}");
    assert_eq!(before,(1+EXPECTED,1));
    assert_eq!(after,(1,1));
    assert_eq!(closed.1,0);
    if EXPECTED==0 {assert!(!active); assert_eq!(closed,(0,0));}
}
""".replace("CONTROL",label).replace("EXPECTED",expect))
