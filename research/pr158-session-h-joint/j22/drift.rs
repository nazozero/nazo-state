//! Compare real per-thread samples on a dedicated control, never a timed service.
#[path = "burst/crates/nazo-state-server/src/diagnostics/cpu.rs"]
mod cpu;
use std::time::{Duration, Instant};
fn main() {
    for gap_ns in [0u64,500,4000,7999,12000,50000] {
        let n=if gap_ns<8_000 {100_000} else {20_000};
        let mut deltas=Vec::with_capacity(n);
        let mut w=cpu::Window::default();
        let mut previous=Instant::now();
        for _ in 0..n {
            while previous.elapsed()<Duration::from_nanos(gap_ns){std::hint::spin_loop();}
            previous=Instant::now();
            let early=w.start(true).unwrap().micros;
            let direct=cpu::sample().unwrap().micros;
            deltas.push(direct.saturating_sub(early));
        }
        deltas.sort_unstable();
        let mut flip=vec![];
        for extra in [0,1,2,4,7,8,20,100] {
            // A reference wait of 10,000 + extra µs. Would the other
            // estimate still place it above the identical threshold?
            flip.push(deltas.iter().filter(|&&delta|delta>extra).count());
        }
        println!(r#"{{"gap_ns":{gap_ns},"n":{n},"diff_us":[{},{},{},{}],"model_flips":{flip:?},"margin_us":[0,1,2,4,7,8,20,100]}}"#,
            deltas[n/2],deltas[n*95/100],deltas[n*99/100],deltas[n-1]);
    }
}
