use hdrhistogram::Histogram;
use std::{io::{BufRead,BufReader,Read,Write},net::TcpStream,time::{Instant,Duration},sync::Barrier,fs};
fn mix(mut x:u64)->u64{x=(x^(x>>30)).wrapping_mul(0xbf58476d1ce4e5b9);x=(x^(x>>27)).wrapping_mul(0x94d049bb133111eb);x^(x>>31)}
fn pin(core:usize){unsafe{let mut m:libc::cpu_set_t=std::mem::zeroed();libc::CPU_SET(core,&mut m);assert_eq!(libc::sched_setaffinity(0,std::mem::size_of_val(&m),&m),0)}}
fn frame(parts:&[&[u8]])->Vec<u8>{let mut b=Vec::new();write!(b,"*{}\r\n",parts.len()).unwrap();for v in parts{write!(b,"${}\r\n",v.len()).unwrap();b.extend_from_slice(v);b.extend_from_slice(b"\r\n")}b}
fn main(){let a:Vec<_>=std::env::args().collect();let addr=&a[1];let verb=&a[2];let width:usize=a[3].parse().unwrap();let seed:u64=a[4].parse().unwrap();let pins:Vec<usize>=a[5].split(',').map(|s|s.parse().unwrap()).collect();
 let corpus=fs::read(&a[6]).unwrap();let count=1024usize;let callers:usize=a[7].parse().unwrap();assert!(matches!(callers,4|16));assert_eq!(corpus.len(),(count+1)*width);let value=&corpus[count*width..];
 let get=verb=="GET";let requests:Vec<Vec<u8>>=(0..count).map(|i|{let key=format!("k:{i:012}");match verb.as_str(){"GET"=>frame(&[b"GET",key.as_bytes()]),"SET"=>frame(&[b"SET",key.as_bytes(),value]),"SETEX"=>frame(&[b"SETEX",key.as_bytes(),b"300",value]),_=>panic!()}}).collect();
 let origin=std::sync::OnceLock::<Instant>::new();let ready=Barrier::new(callers+1);let begin=Barrier::new(callers+1);let finished=Barrier::new(callers+1);
 let per=131072/callers;let (wall,h,qe,ee)=std::thread::scope(|scope|{let mut jobs=vec![];for id in 0..callers{let(ready,begin,finished,req,corpus)=(&ready,&begin,&finished,&requests,&corpus);let origin=&origin;let core=pins[id%pins.len()];
 jobs.push(scope.spawn(move||{pin(core);assert_eq!(unsafe{libc::prctl(libc::PR_SET_TIMERSLACK,1usize,0usize,0usize,0usize)},0);let mut e2e=Histogram::<u64>::new(3).unwrap();let mut lag=Histogram::<u64>::new(3).unwrap();let mut net=TcpStream::connect(addr).unwrap();net.set_nodelay(true).unwrap();net.set_read_timeout(Some(Duration::from_secs(4))).unwrap();let mut reader=BufReader::new(net.try_clone().unwrap());let mut h=Histogram::<u64>::new(3).unwrap();let mut line=Vec::with_capacity(32);let mut body=vec![0;width+2];let header=format!("${width}\r\n").into_bytes();
 ready.wait();begin.wait();
 for j in 0..per{let slot=mix(seed^(j*callers+id)as u64)as usize%count;let q=&req[slot];line.clear();let due=*origin.get().unwrap()+Duration::from_nanos(((j*callers+id) as u64)*2500);if let Some(pause)=due.checked_duration_since(Instant::now()){std::thread::sleep(pause);}let t=Instant::now();lag.record(t.saturating_duration_since(due).as_nanos().max(1) as u64).unwrap();net.write_all(q).unwrap();reader.read_until(b'\n',&mut line).unwrap();
 if get{assert_eq!(line,header);reader.read_exact(&mut body).unwrap();}else{assert_eq!(line,b"+OK\r\n");}
 let end=Instant::now();let ns=(end-t).as_nanos() as u64;e2e.record(end.saturating_duration_since(due).as_nanos().max(1) as u64).unwrap();
 if get{assert_eq!(&body[..width],&corpus[slot*width..(slot+1)*width]);assert_eq!(&body[width..],b"\r\n");}
 h.record(ns.max(1)).unwrap();
 }let last=Instant::now();finished.wait();(h,lag,e2e,last)}));}
 ready.wait();let start=Instant::now()+Duration::from_millis(2);origin.set(start).unwrap();begin.wait();finished.wait();let mut h=Histogram::new(3).unwrap();let mut qe=Histogram::new(3).unwrap();let mut ee=Histogram::new(3).unwrap();let mut last=start;
 for j in jobs{let(hist,lag,e2e,l)=j.join().unwrap();h.add(&hist).unwrap();qe.add(&lag).unwrap();ee.add(&e2e).unwrap();last=last.max(l);}
 ((last-start).as_nanos() as f64,h,qe,ee)});
 let ops=callers*per;assert_eq!(h.len(),ops as u64);let q=|p|h.value_at_quantile(p) as f64/1000.;
 println!("{}",serde_json::json!({"ops":ops,"ops_s":ops as f64*1e9/wall,"p50_us":q(0.5),"p95_us":q(0.95),"p99_us":q(0.99),"p999_us":q(0.999),"wall_ns":wall as u64,"lag_p99_us":qe.value_at_quantile(0.99) as f64/1000.,"lag_p999_us":qe.value_at_quantile(0.999) as f64/1000.,"scheduled_p99_us":ee.value_at_quantile(0.99) as f64/1000.,"scheduled_p999_us":ee.value_at_quantile(0.999) as f64/1000.}));
}
