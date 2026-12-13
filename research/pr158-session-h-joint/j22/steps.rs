// Cross-check changes between consecutive, immediately adjacent kernel readings.
use std::time::{Duration,Instant};
fn thread_ns()->u64 {
    let mut t=libc::timespec{tv_sec:0,tv_nsec:0};
    // SAFETY: t is valid for one CLOCK_THREAD_CPUTIME_ID reading.
    assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID,&mut t)},0);
    t.tv_sec as u64*1_000_000_000+t.tv_nsec as u64
}
fn usage_ns()->u64 {
    let mut t=std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage initializes the complete struct on success.
    assert_eq!(unsafe{libc::getrusage(libc::RUSAGE_THREAD,t.as_mut_ptr())},0);
    let t=unsafe{t.assume_init()};
    ((t.ru_utime.tv_sec+t.ru_stime.tv_sec) as u64*1_000_000+(t.ru_utime.tv_usec+t.ru_stime.tv_usec) as u64)*1000
}
fn main(){
    for style in 0..3 {
    for gap in [0,4000] {
        let mut deltas=[Vec::with_capacity(200000),Vec::with_capacity(200000)];
        let pair = || match style {0=>[usage_ns(),0],1=>[0,thread_ns()],_=>[usage_ns(),thread_ns()]};
        let mut old=pair();
        let mut last=Instant::now();
        let mut near=0;
        for _ in 0..200000 {
            while last.elapsed()<Duration::from_nanos(gap){std::hint::spin_loop();}
            let now=pair();
            let mark=Instant::now();
            if mark.duration_since(last)<Duration::from_micros(8) {
                near+=1;
                for i in 0..2 { deltas[i].push(now[i].saturating_sub(old[i])); }
            }
            old=now;last=mark;
        }
        for (i,d) in deltas.iter_mut().enumerate(){
            if style<2 && i!=style {continue;}
            d.sort_unstable();
            let zeros=d.partition_point(|v|*v==0);
            let high=d.len()-d.partition_point(|v|*v<100000);
            let clock=["usage","thread"][i];
            println!(r#"{{"mix":{style},"gap_ns":{gap},"clock":"{clock}","iterations":200000,"under_8_us":{near},"zero":{zeros},"at_least_100_us":{high},"ns":[{},{},{},{}]}}"#,d[near/2],d[near*99/100],d[near*999/1000],d[near-1]);
        }
    }
    }
}
