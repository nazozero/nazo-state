use nazo_state::{ByteStore, TypedStore};
use std::{env, sync::{Arc, Barrier, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};

fn pin(cpu: usize) {
    unsafe {
        let mut mask: libc::cpu_set_t = std::mem::zeroed();
        libc::CPU_SET(cpu, &mut mask);
        assert_eq!(libc::sched_setaffinity(0, std::mem::size_of_val(&mask), &mask), 0);
    }
}
fn sample() -> (u64, i64) {
    unsafe {
        let mut t = std::mem::MaybeUninit::uninit();
        let mut u = std::mem::MaybeUninit::uninit();
        assert_eq!(libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, t.as_mut_ptr()), 0);
        assert_eq!(libc::getrusage(libc::RUSAGE_THREAD, u.as_mut_ptr()), 0);
        let t = t.assume_init();
        (t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64, u.assume_init().ru_minflt)
    }
}
fn p99(times: &mut [u64]) -> f64 {
    times.sort_unstable();
    times[(times.len()*99).div_ceil(100)-1] as f64 / 1000.0
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let size: usize = args[1].parse().unwrap();
    let cpus: Vec<usize> = args[2].split(',').map(|v| v.parse().unwrap()).collect();
    let count = 1280u64;
    let churn = args.get(3).is_some_and(|v| v == "churn");
    let mut initial = vec![17u8;size];
    initial[..8].copy_from_slice(&0u64.to_le_bytes());
    initial[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
    let db = Arc::new(ByteStore::new(4));
    db.set(&0u64.to_le_bytes(), &initial);
    let typed=TypedStore::<u64, Vec<u8>>::from_bytes(db.clone());
    let gate=Barrier::new(3);
    let done=AtomicBool::new(false);
    std::thread::scope(|scope| {
        let readers: Vec<_>=(0..2).map(|id| {
            let (db,gate,done,initial)=(&db,&gate,&done,&initial);
            let core=cpus[id % cpus.len()];
            scope.spawn(move || {
                pin(core);
                let mut prev=0;
                let mut misses=0u64;
                let mut latency=Vec::with_capacity(32768);
                gate.wait();
                let (c0,f0)=sample();
                while !done.load(Ordering::Acquire) {
                    let now=Instant::now();
                    let Some(val)=db.get_owned(&0u64.to_le_bytes()) else {
                        assert!(churn);
                        misses+=1;
                        continue;
                    };
                    latency.push(now.elapsed().as_nanos() as u64);
                    let seq=u64::from_le_bytes(val[..8].try_into().unwrap());
                    let mirror=u64::from_le_bytes(val[8..16].try_into().unwrap());
                    assert_eq!(seq,!mirror);
                    assert!(seq>=prev && seq<=count);
                    prev=seq;
                    assert!(val.len()==size || (churn && (val.len()==size/4 || val.len()==16)));
                    assert!(std::hint::black_box(&val[16..]) == &initial[16..val.len()]);
                }
                let (c1,f1)=sample();
                (latency,c1-c0,f1-f0,misses)
            })
        }).collect();
        pin(cpus[2 % cpus.len()]);
        let mut writer=Vec::with_capacity(count as usize);
        let mut planned=Vec::with_capacity(count as usize);
        gate.wait();
        let mut replacement=initial.clone();
        let start=Instant::now();
        let c0=sample().0;
        for i in 1..=count {
            let due=start+Duration::from_micros(i * if churn { 500 } else { 250 });
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            let now=Instant::now();
            if churn {
                if i % 4 == 1 {
                    assert!(db.delete(&0u64.to_le_bytes()).unwrap());
                } else {
                    let width=match i % 4 { 0=>size, 2=>16, _=>size/4 };
                    replacement[..8].copy_from_slice(&i.to_le_bytes());
                    replacement[8..16].copy_from_slice(&(!i).to_le_bytes());
                    db.set(&0u64.to_le_bytes(), &replacement[..width]);
                }
            } else {
                assert!(typed.update_field::<16>(&0,0,|field| {
                field[..8].copy_from_slice(&i.to_le_bytes());
                field[8..].copy_from_slice(&(!i).to_le_bytes());
                Ok(())
                }).unwrap());
            }
            let end=Instant::now();
            writer.push((end-now).as_nanos() as u64);
            planned.push((end-due).as_nanos() as u64);
        }
        let cpu=sample().0-c0;
        let dur=start.elapsed().as_secs_f64();
        done.store(true, Ordering::Release);
        let (mut times,mut readcpu,mut faults)=(Vec::new(),0u64,0i64);
        let mut missed=0u64;
        for handle in readers {
            let (mut got,c,f,m)=handle.join().unwrap(); missed+=m;
            times.append(&mut got);readcpu+=c;faults+=f;
        }
        let n=times.len() as f64;
        assert!(n>=2.0);
        let actual=db.get_owned(&0u64.to_le_bytes()).unwrap();
        assert_eq!(&actual[..8],&count.to_le_bytes());
        println!("{},{},{},{},{},{},{},{},{},{}", n as u64, n/dur, readcpu as f64/n, p99(&mut times),
            faults as f64/n, count as f64/dur, cpu as f64/count as f64, p99(&mut writer),p99(&mut planned),missed);
    });
}
