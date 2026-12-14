//! Shared EmbeddedCommands instance. Fixed work. All bytes verified in timing and after.
use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::{
    env, fs,
    io::{self, Write},
    process::Command,
    sync::Barrier,
    thread,
    time::Instant,
};
fn bulk(v: &[u8]) -> Vec<u8> {
    let mut r = format!("{}{}\r\n", '$', v.len()).into_bytes();
    r.extend_from_slice(v);
    r.extend_from_slice(b"\r\n");
    r
}
fn frame(a: &[&[u8]]) -> Vec<u8> {
    let mut r = format!("*{}\r\n", a.len()).into_bytes();
    for s in a {
        r.extend(bulk(s));
    }
    r
}
fn sync(text: &str, reply: &str) {
    println!("{text}");
    io::stdout().flush().unwrap();
    let mut s = String::new();
    io::stdin().read_line(&mut s).unwrap();
    assert_eq!(s.trim(), reply);
}
fn sched() -> [u64; 2] {
    let s = fs::read_to_string("/proc/thread-self/schedstat").unwrap();
    let mut v = s
        .split_whitespace()
        .skip(1)
        .map(|i| i.parse::<u64>().unwrap());
    [v.next().unwrap(), v.next().unwrap()]
}
fn main() {
    let a = env::args().collect::<Vec<_>>();
    let (surface, op, option) = (&a[1], &a[2], &a[3]);
    let (n, _size, batches): (usize, usize, usize) = (
        a[4].parse().unwrap(),
        a[5].parse().unwrap(),
        a[6].parse().unwrap(),
    );
    let resp = match surface.as_str() {
        "request" => true,
        "commands" => false,
        _ => panic!(),
    };
    let store = ByteStore::new(128);
    let service = EmbeddedCommands::memory(&store);
    if option != "default" {
        let (name, v) = option.split_once('=').unwrap();
        let mut ctl = service.connect(RespVersion::Resp2);
        assert_eq!(
            ctl.command(&[b"CONFIG", b"SET", name.as_bytes(), v.as_bytes()])
                .unwrap(),
            b"+OK\r\n"
        );
        let out = ctl.command(&[b"CONFIG", b"GET", name.as_bytes()]).unwrap();
        assert!(
            out.ends_with(&bulk(v.as_bytes())),
            "{:?}",
            String::from_utf8_lossy(&out)
        );
    }
    const B: usize = 16;
    let ready = Barrier::new(n + 1);
    let (ready, service) = (&ready, &service);
    thread::scope(|scope| {
        let mut threads = Vec::new();
        for t in 0..n {
            threads.push(scope.spawn(move || {
                let path = fs::read_link("/proc/thread-self").unwrap();
                let tid = path.file_name().unwrap().to_str().unwrap();
                assert!(
                    Command::new("taskset")
                        .args([
                            "-pc",
                            &env::var("A_CPUS")
                                .unwrap()
                                .split(',')
                                .nth(t)
                                .unwrap()
                                .to_string(),
                            tid
                        ])
                        .output()
                        .unwrap()
                        .status
                        .success()
                );
                let mut lat = vec![u64::MAX; batches];
                assert!(!resp);
                let requests = match op.as_str() {
                    "open" => 0,
                    "ping" => 1,
                    "retain" => 32,
                    _ => panic!(),
                };
                let run = |_: usize| {
                    for _ in 0..B {
                        let mut c = service.connect(RespVersion::Resp2);
                        for _ in 0..requests {
                            assert_eq!(c.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
                        }
                        drop(c);
                    }
                };
                for j in 0..32 {
                    run(j);
                }
                ready.wait();
                ready.wait();
                let before = sched();
                for (j, row) in lat.iter_mut().enumerate() {
                    let now = Instant::now();
                    run(j + 512);
                    *row = now.elapsed().as_nanos() as u64;
                }
                let after = sched();
                ready.wait();
                ready.wait();
                (lat, after[0] - before[0], after[1] - before[1])
            }));
        }
        ready.wait();
        sync("ready", "go");
        let now = Instant::now();
        ready.wait();
        ready.wait();
        let ns = now.elapsed().as_nanos();
        sync(&format!("{ns}"), "verify");
        ready.wait();
        let mut lat = Vec::new();
        let (mut wait, mut slices) = (0, 0);
        for h in threads {
            let (v, d, c) = h.join().unwrap();
            lat.extend(v);
            wait += d;
            slices += c;
        }
        lat.sort_unstable();
        let p = |n: usize| lat[(lat.len() * n).div_ceil(1000) - 1];
        println!(
            "{} {} {} {} {wait} {slices}",
            p(500),
            p(950),
            p(990),
            p(999)
        );
    });
}
