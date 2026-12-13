use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::{Arc, Barrier},
    time::{Duration, Instant},
};
fn bulk(v: &[u8], out: &mut Vec<u8>) {
    write!(out, "${}\r\n", v.len()).unwrap();
    out.extend(v);
    out.extend(b"\r\n");
}
fn exec(s: &mut TcpStream, q: &[u8], r: &[u8], buf: &mut [u8]) -> u64 {
    let t = Instant::now();
    s.write_all(q).unwrap();
    s.read_exact(&mut buf[..r.len()]).unwrap();
    let ns = t.elapsed().as_nanos() as u64;
    assert!(r == &buf[..r.len()], "RESP mismatch");
    ns
}
fn gate() {
    let mut l = String::new();
    assert!(std::io::stdin().read_line(&mut l).unwrap() > 0);
}
fn main() {
    let a = std::env::args().collect::<Vec<_>>();
    let addr = &a[1];
    let op = &a[2];
    let p: usize = a[3].parse().unwrap();
    let n: usize = a[4].parse().unwrap();
    let count: usize = a[5].parse().unwrap();
    let size: usize = a[6].parse().unwrap();
    let b = Arc::new(Barrier::new(n + 1));
    let mut all = vec![];
    for id in 0..n {
        let (addr, op, b) = (addr.clone(), op.clone(), b.clone());
        all.push(std::thread::spawn(move || {
            let mut s = TcpStream::connect(addr).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
            s.set_nodelay(true).unwrap();
            let keys: Vec<_> = (0..256).map(|i| format!("u{id:03}:key:{i:06}")).collect();
            let v = |i: usize, epoch: usize| {
                (0..size)
                    .map(|j| (j * 73 + i * 17 + epoch * 31 + id) as u8)
                    .collect::<Vec<u8>>()
            };
            let mut buf = vec![0; (size + 64) * p * 4 + 65536];
            let mut values: Vec<_> = (0..256).map(|i| v(i, 0)).collect();
            for (k, x) in keys.iter().zip(&values) {
                let mut q = b"*3\r\n$3\r\nSET\r\n".to_vec();
                bulk(k.as_bytes(), &mut q);
                bulk(x, &mut q);
                exec(&mut s, &q, b"+OK\r\n", &mut buf);
            }
            let mut blocks = vec![];
            // Repeated schedule has two phases of changed SETs. Store exact expected replies.
            for j in 0..2560 / p {
                let (mut q, mut r) = (vec![], vec![]);
                for t in j * p..(j + 1) * p {
                    let i = (t * 197 + 7) & 255;
                    match op.as_str() {
                        "set" | "mix" if op == "set" || t % 5 == 0 => {
                            q.extend(b"*3\r\n$3\r\nSET\r\n");
                            bulk(keys[i].as_bytes(), &mut q);
                            values[i] = v(i, 1 - (t / if op == "set" { 256 } else { 1280 }) % 2);
                            bulk(&values[i], &mut q);
                            r.extend(b"+OK\r\n");
                        }
                        "get" | "mix" | "miss" => {
                            q.extend(b"*2\r\n$3\r\nGET\r\n");
                            bulk(keys[i].as_bytes(), &mut q);
                            if op == "miss" {
                                let l = q.len();
                                q[l - 3] = b'X';
                                r.extend(b"$-1\r\n");
                            } else {
                                bulk(&values[i], &mut r);
                            }
                        }
                        "getex" => {
                            q.extend(b"*4\r\n$5\r\nGETEX\r\n");
                            bulk(keys[i].as_bytes(), &mut q);
                            bulk(b"PX", &mut q);
                            bulk(b"3600000", &mut q);
                            bulk(&values[i], &mut r);
                        }
                        "mget" => {
                            q.extend(b"*5\r\n$4\r\nMGET\r\n");
                            r.extend(b"*4\r\n");
                            for x in 0..4 {
                                let k = (i + x) & 255;
                                bulk(keys[k].as_bytes(), &mut q);
                                bulk(&values[k], &mut r);
                            }
                        }
                        "ping" => {
                            q.extend(b"*1\r\n$4\r\nPING\r\n");
                            r.extend(b"+PONG\r\n");
                        }
                        _ => panic!(),
                    }
                }
                blocks.push((q, r));
            }
            let mut times = Vec::with_capacity(count);
            let run = |k: usize, s: &mut TcpStream, buf: &mut [u8]| {
                let (q, r) = &blocks[k % blocks.len()];
                exec(s, q, r, buf)
            };
            for k in 0..blocks.len() * 4 {
                run(k, &mut s, &mut buf);
            }
            b.wait();
            b.wait();
            for k in 0..count {
                times.push(run(k, &mut s, &mut buf));
            }
            b.wait();
            b.wait();
            for (k, x) in keys.iter().zip(&values) {
                let mut q = b"*2\r\n$3\r\nGET\r\n".to_vec();
                bulk(k.as_bytes(), &mut q);
                let mut r = vec![];
                bulk(x, &mut r);
                exec(&mut s, &q, &r, &mut buf);
                if op == "getex" {
                    // Validate the deadline after all timed work and final values.
                    let mut q = b"*2\r\n$4\r\nPTTL\r\n".to_vec();
                    bulk(k.as_bytes(), &mut q);
                    s.write_all(&q).unwrap();
                    let mut end = 0;
                    loop {
                        assert!(end < 32, "oversized integer reply");
                        s.read_exact(&mut buf[end..end + 1]).unwrap();
                        end += 1;
                        if end >= 2 && &buf[end - 2..end] == b"\r\n" {
                            break;
                        }
                    }
                    assert_eq!(buf[0], b':');
                    let ttl: i64 = std::str::from_utf8(&buf[1..end - 2])
                        .unwrap()
                        .parse()
                        .unwrap();
                    assert!(ttl > 0 && ttl <= 3_600_000, "GETEX deadline {ttl}");
                }
            }
            times
        }));
    }
    b.wait();
    println!("ready");
    gate();
    let t = Instant::now();
    b.wait();
    b.wait();
    let ns = t.elapsed().as_nanos();
    println!("{ns}");
    gate();
    b.wait();
    let mut v = vec![];
    for a in all {
        v.extend(a.join().unwrap());
    }
    v.sort_unstable();
    for pc in [500, 950, 990, 999] {
        print!("{} ", v[(pc * v.len()).div_ceil(1000) - 1]);
    }
    println!();
}
