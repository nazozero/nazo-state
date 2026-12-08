//! Real RESP client. Durations for INCR and MGET are complete P16 and P8 pipeline RTTs.
use std::{env,fs,io::{BufRead,BufReader,Read,Write},net::TcpStream,sync::Barrier,time::{Duration,Instant}};
type Peer = BufReader<TcpStream>;
fn connect(addr:&str)->Peer {
    let s=TcpStream::connect(addr).unwrap();s.set_nodelay(true).unwrap();s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();BufReader::new(s)
}
fn arg(v:&[u8],out:&mut Vec<u8>){write!(out,"${}\r\n",v.len()).unwrap();out.extend_from_slice(v);out.extend_from_slice(b"\r\n");}
fn line<'a>(p:&mut Peer,buf:&'a mut Vec<u8>)-> &'a [u8] {
    buf.clear();assert!(p.read_until(b'\n',buf).unwrap()>0);
    buf.strip_suffix(b"\r\n").unwrap()
}
fn cpus(pid:&str)->std::collections::BTreeMap<String,u64> {
    fs::read_dir(format!("/proc/{pid}/task")).unwrap().filter_map(Result::ok)
        .filter_map(|e|{
            let name=fs::read_to_string(e.path().join("comm")).ok()?.trim().to_string();
            let runtime=fs::read_to_string(e.path().join("schedstat")).ok()?;
            Some((name,runtime.split_whitespace().next()?.parse().ok()?))
        }).collect()
}
fn pss(pid:&str)->usize {
    fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).unwrap().lines()
        .find_map(|s|s.strip_prefix("Pss:")).unwrap().split_whitespace().next().unwrap().parse().unwrap()
}
const MASK:u64=0x748cf215ed991719;
fn seed(addr:&str){
    let mut p=connect(addr);let mut req=Vec::new();let mut b=Vec::new();
    for first in (0..1u64<<20).step_by(1024) {
        req.clear();
        for group in (first..first+1024).step_by(16){
            req.extend_from_slice(b"*33\r\n$4\r\nMSET\r\n");
            for k in group..group+16{arg(&k.to_le_bytes(),&mut req);arg(&(k^MASK).to_le_bytes(),&mut req);}
        }
        p.get_mut().write_all(&req).unwrap();for _ in 0..64{assert_eq!(line(&mut p,&mut b),b"+OK");}
    }
    // Verify the full seeded range once outside all latency and CPU windows.
    for first in (0..1u64<<20).step_by(512) {
        req.clear();
        for group in (first..first+512).step_by(32) {
            req.extend_from_slice(b"*33\r\n$4\r\nMGET\r\n");
            for k in group..group+32 {arg(&k.to_le_bytes(),&mut req);}
        }
        p.get_mut().write_all(&req).unwrap();
        for group in (first..first+512).step_by(32) {
            assert_eq!(line(&mut p,&mut b),b"*32");
            for k in group..group+32 {
                assert_eq!(line(&mut p,&mut b),b"$8");
                let mut value=[0u8;10];p.read_exact(&mut value).unwrap();
                assert_eq!(&value[..8],&(k^MASK).to_le_bytes());
                assert_eq!(&value[8..],b"\r\n");
            }
        }
    }
}
fn mix(mut x:u64)->u64{
    x=(x^(x>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x=(x^(x>>27)).wrapping_mul(0x94d049bb133111eb);(x^(x>>31))&((1<<20)-1)
}
fn run(addr:&str,pid:&str,tag:&str,threads:usize,windows:usize,offered:u64){
    let reads=tag=="million";let pipeline=if reads{8}else{16};
    let mut ctl=connect(addr);let mut reply=Vec::new();
    if !reads {
        ctl.get_mut().write_all(b"*3\r\n$3\r\nSET\r\n$10\r\nshared-hot\r\n$1\r\n0\r\n").unwrap();
        assert_eq!(line(&mut ctl,&mut reply),b"+OK");
    }
    let barrier=Barrier::new(threads+1);
    let due=Instant::now()+Duration::from_millis(100);
    let before=cpus(pid);
    let mut out=std::thread::scope(|scope|{
        let hs=(0..threads).map(|id|{
            let barrier=&barrier;
            scope.spawn(move||{
                let mut peer=connect(addr);let mut req=Vec::new();let mut buf=Vec::new();
                let mut lat=Vec::with_capacity(windows);let mut e2e=Vec::with_capacity(windows);
                let mut vals=Vec::with_capacity(if reads{0}else{windows*pipeline});
                let mut keys=[0u64;64];
                let incr=b"*2\r\n$4\r\nINCR\r\n$10\r\nshared-hot\r\n".repeat(pipeline);
                barrier.wait();
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                for batch in 0..windows {
                    req.clear();
                    if reads {
                        for p in 0..pipeline{
                            req.extend_from_slice(b"*9\r\n$4\r\nMGET\r\n");
                            for j in 0..8 {
                                let k=mix((((batch*threads+id)*pipeline+p)*8+j) as u64);
                                keys[p*8+j]=k;arg(&k.to_le_bytes(),&mut req);
                            }
                        }
                    }
                    let scheduled=if offered>0{
                        let slot=((batch*threads+id)*pipeline) as u64;
                        let time=due+Duration::from_nanos(slot*1_000_000_000/offered);
                        std::thread::sleep(time.saturating_duration_since(Instant::now()));
                        Some(time)
                    }else{None};
                    let start=Instant::now();
                    peer.get_mut().write_all(if reads{&req}else{&incr}).unwrap();
                    for p in 0..pipeline {
                        if reads {
                            assert_eq!(line(&mut peer,&mut buf),b"*8");
                            for j in 0..8{
                                assert_eq!(line(&mut peer,&mut buf),b"$8");
                                let mut value=[0u8;10];peer.read_exact(&mut value).unwrap();
                                assert_eq!(&value[..8],&(keys[p*8+j]^MASK).to_le_bytes());
                                assert_eq!(&value[8..],b"\r\n");
                            }
                        }else{
                            let n=line(&mut peer,&mut buf).strip_prefix(b":").unwrap();
                            let n=str::from_utf8(n).unwrap().parse::<u64>().unwrap();
                            assert!(vals.last().is_none_or(|v|*v<n));vals.push(n);
                        }
                    }
                    let end=Instant::now();
                    lat.push(end.duration_since(start).as_nanos() as u64);
                    e2e.push(end.duration_since(scheduled.unwrap_or(start)).as_nanos() as u64);
                }
                (Instant::now(),vals,lat,e2e)
            })
        }).collect::<Vec<_>>();barrier.wait();hs.into_iter().map(|h|h.join().unwrap()).collect::<Vec<_>>()
    });
    let after=cpus(pid);let mem=pss(pid);
    let cost:u64=after.iter().map(|(name,x)|x-before[name]).sum();
    let active=after.iter().filter(|(name,x)|name.starts_with("nazo-io-") && **x-before[*name]>cost/20).count();
    let elapsed=out.iter().map(|u|u.0).max().unwrap().duration_since(due).as_secs_f64();
    let count=threads*windows*pipeline;
    if !reads {
        let mut vals:Vec<_>=out.iter_mut().flat_map(|u|u.1.drain(..)).collect();
        vals.sort_unstable();assert!(vals.into_iter().eq(1..=count as u64));
    }
    let mut latency:Vec<_>=out.iter_mut().flat_map(|u|u.2.drain(..)).collect();latency.sort_unstable();
    let mut planned:Vec<_>=out.iter_mut().flat_map(|u|u.3.drain(..)).collect();planned.sort_unstable();
    let at=(latency.len()*99).div_ceil(100)-1;
    println!("{tag},{threads},{pipeline},{windows},{offered},{:.2},{:.2},{},{},{},{}",count as f64/elapsed,
        cost as f64/count as f64,latency[at],planned[at],mem,active);
}
fn main(){
    let a:Vec<_>=env::args().collect();
    run(&a[1],&a[2],"counter",4,2048,0);
    run(&a[1],&a[2],"counter",4,2048,150_000);
    run(&a[1],&a[2],"counter",4,8192,2_000_000);
    run(&a[1],&a[2],"counter",4,8192,3_000_000);
    seed(&a[1]);
    run(&a[1],&a[2],"million",2,2048,0);
}
