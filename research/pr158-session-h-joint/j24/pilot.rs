mod age;
use std::{hint::black_box, time::{Duration,Instant},sync::OnceLock};
fn prior() -> u32 {
    static START:OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs() as u32 & 0xffffff
}
fn candidate() -> u32 {
    static START:OnceLock<(Instant, Option<Duration>)> = OnceLock::new();
    let (fine, coarse) = START.get_or_init(|| (Instant::now(),age::coarse_monotonic()));
    let age = coarse.and_then(|t| age::coarse_monotonic().map(|now|now.saturating_sub(t))).unwrap_or_else(||fine.elapsed());
    age.as_secs() as u32 & 0xffffff
}
fn thread_ns() -> u64 {
    let mut t=libc::timespec{tv_sec:0,tv_nsec:0};
    assert_eq!(unsafe {libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID,&mut t)},0);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}
fn run(name:&str,r:u32,f:impl Fn()->u32) {
    let n=2_000_000u64;
    black_box(f());
    let t=Instant::now();let cpu=thread_ns();
    for _ in 0..n {black_box(f());}
    let cpu=thread_ns()-cpu;let ns=t.elapsed().as_nanos();
    println!(r#"{{"test":"read","arm":"{name}","r":{r},"n":{n},"cpu_ns":{cpu},"wall_ns":{ns}}}"#)
}
fn main(){
    let mut res=libc::timespec{tv_sec:0,tv_nsec:0};
    assert_eq!(unsafe{libc::clock_getres(libc::CLOCK_MONOTONIC_COARSE,&mut res)},0);
    let coarse=age::coarse_monotonic().unwrap();let f=Instant::now();
    let mut n=0;let mut last=coarse;let mut delta=0;let mut reverse=0;
    let mut changed=0;let mut skipped=0;let mut huge=0;
    let mut seen=0;
    while f.elapsed()<Duration::from_millis(3300){
        let left=f.elapsed();
        let at=age::coarse_monotonic().unwrap();
        let right=f.elapsed();
        if right-left>=Duration::from_micros(32){skipped+=1;continue}
        let dt=at.saturating_sub(coarse);
        if at<last {reverse+=1;}
        if at!=last {changed+=1;}
        if left.as_secs()!=right.as_secs(){skipped+=1;continue}
        if dt.as_secs()!=left.as_secs(){delta+=1;}
        if dt.abs_diff(left)>Duration::from_millis(2){huge+=1}
        seen=seen.max(dt.abs_diff(left).as_nanos());
        last=at;n+=1;
    }
    println!(r#"{{"test":"edge","resolution_ns":{},"n":{n},"changed":{changed},"reverse":{reverse},"seconds_differ":{delta},"over_2_ms":{huge},"largest_ns":{seen},"uncertain":{skipped}}}"#,res.tv_nsec);
    for r in 0..6 {
        if r%2==0{run("prior",r,prior);run("coarse",r,candidate);}
        else {run("coarse",r,candidate);run("prior",r,prior);}
    }
}
