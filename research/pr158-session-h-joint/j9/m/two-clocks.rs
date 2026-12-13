//! Exact product source for both calls; six balanced windows and self alias.
//! A timing control only. No observer is installed on product binaries.
#[path = "../sq6-a/exact/crates/nazo-state-server/src/diagnostics/cpu.rs"]
mod original;
#[path = "../sq6-a/threaded/crates/nazo-state-server/src/diagnostics/cpu.rs"]
mod alternate;
use std::{hint::black_box, time::Instant};

fn legacy() -> u64 {original::sample().unwrap().micros}
fn newer() -> u64 {alternate::sample().unwrap().micros}

fn main() {
    let loaders: [fn() -> u64; 3]=[legacy, legacy, newer];
    let ids=["getrusage","same","thread_time"];
    let loops=1048576;
    for f in loaders {
        for _ in 0..8192 { black_box(f()); }
    }
    for (r,order) in [[0,1,2],[2,1,0],[2,0,1],[1,0,2],[1,2,0],[0,2,1]].into_iter().enumerate(){
        for i in order {
            let f=black_box(loaders[i]);
            let start=legacy();
            let wall=Instant::now();
            let mut last=f();
            for _ in 1..loops {
                let now=black_box(f());
                assert!(last<=now);
                last=now;
            }
            let elapsed=wall.elapsed().as_nanos();
            let used=legacy()-start;
            println!(r#"{{"arm":"{}","r":{},"work":{},"wall_ns":{},"cpu_us":{},"cpu_ns_per_sample":{:.6}}}"#,
                ids[i],r,loops,elapsed,used,used as f64*1000.0/loops as f64);
        }
    }
}
