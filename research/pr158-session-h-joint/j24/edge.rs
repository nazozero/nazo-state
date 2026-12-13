//! Synthetic two clocks in a separate executable. Never used in a timed panel.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use nazo_state::{AccessConfig, AccessMode, ByteStore};
static STEP: AtomicUsize = AtomicUsize::new(0);
static SCENARIO: AtomicUsize = AtomicUsize::new(0);
#[unsafe(no_mangle)]
unsafe extern "C" fn clock_gettime(id: libc::clockid_t, out: *mut libc::timespec) -> libc::c_int {
    let step=STEP.load(Relaxed);
    if step==0 || !matches!(id,libc::CLOCK_MONOTONIC|libc::CLOCK_MONOTONIC_COARSE) {
        return unsafe{libc::syscall(libc::SYS_clock_gettime,id,out) as libc::c_int};
    }
    let coarse=id==libc::CLOCK_MONOTONIC_COARSE;
    let scenario=SCENARIO.load(Relaxed);
    if coarse && (scenario==1 || scenario==2 && step==2) { return -1; }
    // The precise clock advances a second. Coarse ticks on either side of
    // the second boundary lag the precise clock by 200 to 320 microseconds.
    let (sec,ns)=match (coarse,step){
        (true,1)=>(1000,100_000_000),
        (true,2|3)=>(1001,99_990_000),
        (true,_)=>(1001,101_000_000),
        (false,1)=>(1000,100_200_000),
        (false,2)=>(1001,100_250_000),
        (false,3)=>(1001,100_310_000),
        _=>(1001,101_350_000),
    };
    unsafe { out.write(libc::timespec{tv_sec:sec,tv_nsec:ns}); }
    0
}
fn main() {
    let scenario=std::env::args().nth(1).unwrap().parse().unwrap();
    SCENARIO.store(scenario,Relaxed);
    STEP.store(1,Relaxed);
    let db=ByteStore::new(1);
    db.configure_access(AccessConfig{mode:AccessMode::Lru,..Default::default()}).unwrap();
    db.set(b"k",b"data");
    assert_eq!(db.key_memory(b"k").unwrap().idle_seconds,0);
    STEP.store(2,Relaxed);
    db.get(b"k",|v| assert_eq!(v,Some(b"data".as_slice()))).unwrap();
    STEP.store(3,Relaxed);
    let first=db.key_memory(b"k").unwrap().idle_seconds;
    STEP.store(4,Relaxed);
    let later=db.key_memory(b"k").unwrap().idle_seconds;
    STEP.store(0,Relaxed);
    println!(r#"{{"injected":true,"case":{scenario},"first":{first},"later":{later}}}"#);
}
