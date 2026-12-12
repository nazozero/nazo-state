//! Standalone pure-Rust loopback driver; compile with rustc -O.
use std::{io::{BufRead,BufReader,Write},net::TcpStream,time::{Duration,Instant}};
fn command(out:&mut Vec<u8>,args:&[&[u8]]){write!(out,"*{}\r\n",args.len()).unwrap();for a in args{write!(out,"${}\r\n",a.len()).unwrap();out.extend_from_slice(a);out.extend(b"\r\n");}}
fn reply(r:&mut BufReader<TcpStream>)->i64{
    let mut line=Vec::new();r.read_until(b'\n',&mut line).unwrap();assert!(line.len()>=3,"connection closed");
    let n=||std::str::from_utf8(&line[1..line.len()-2]).unwrap().parse::<i64>().unwrap();
    match line[0]{b':'=>n(),b'+'=>0,b'$'=>{let n=n();if n>=0{let mut remaining=n as usize+2;while remaining>0{let b=r.fill_buf().unwrap();assert!(!b.is_empty());let take=b.len().min(remaining);r.consume(take);remaining-=take;}}n},b'*'=>{let n=n();for _ in 0..n{reply(r);}n},_=>panic!("{:?}",String::from_utf8_lossy(&line))}
}
fn main(){
    let args:Vec<_>=std::env::args().collect();let port:u16=args[1].parse().unwrap();let count:usize=args[2].parse().unwrap();let value_size:usize=args[3].parse().unwrap();let pipeline:usize=args[4].parse().unwrap();let millis:u64=args[5].parse().unwrap();let kind=args.get(6).map_or("queue",String::as_str);
    let mut socket=TcpStream::connect(("127.0.0.1",port)).unwrap();socket.set_nodelay(true).unwrap();socket.set_read_timeout(Some(Duration::from_secs(30))).unwrap();let mut read=BufReader::new(socket.try_clone().unwrap());let value=vec![b'x';value_size];
    let mut init=Vec::new();
    if args.get(7).is_some_and(|v|v=="1") {command(&mut init,&[b"FT.CREATE",b"list-index",b"ON",b"HASH",b"PREFIX",b"1",b"bench-list",b"SCHEMA",b"title",b"TEXT"]);socket.write_all(&init).unwrap();reply(&mut read);init.clear();}
    let lifecycle=Instant::now();command(&mut init,&[b"DEL",b"bench-list"]);socket.write_all(&init).unwrap();reply(&mut read);
    for chunk in (0..count).step_by(512){let n=(count-chunk).min(512);let mut args=vec![b"RPUSH".as_slice(),b"bench-list".as_slice()];args.extend((0..n).map(|_|value.as_slice()));init.clear();command(&mut init,&args);socket.write_all(&init).unwrap();reply(&mut read);}
    let initialization_ms=lifecycle.elapsed().as_secs_f64()*1000.0;let mut request=Vec::new();
    if kind=="eval" {let script=format!("for i=1,{} do redis.call('LPUSH',KEYS[1],ARGV[1]);redis.call('RPOP',KEYS[1]);end;return redis.call('LLEN',KEYS[1])",pipeline);command(&mut request,&[b"EVAL",script.as_bytes(),b"1",b"bench-list",&value]);}
    else{if kind=="exec"{command(&mut request,&[b"MULTI"]);}for _ in 0..pipeline{command(&mut request,&[b"LPUSH",b"bench-list",&value]);command(&mut request,&[b"RPOP",b"bench-list"]);}if kind=="exec"{command(&mut request,&[b"EXEC"]);}}
    let responses=if kind=="eval"{1}else{pipeline*2+usize::from(kind=="exec")*2};
    let mut first_batch_us=0.0;
    for i in 0..4{let at=Instant::now();socket.write_all(&request).unwrap();for _ in 0..responses{reply(&mut read);}if i==0{first_batch_us=at.elapsed().as_secs_f64()*1e6;}}
    let mut samples=Vec::new();let start=Instant::now();let duration=Duration::from_millis(millis);
    while start.elapsed()<duration{let sample=Instant::now();socket.write_all(&request).unwrap();for _ in 0..responses{reply(&mut read);}samples.push(sample.elapsed().as_nanos() as u64);}
    let elapsed=start.elapsed().as_secs_f64();let commands=samples.len()*pipeline*2;samples.sort_unstable();
    init.clear();command(&mut init,&[b"LLEN",b"bench-list"]);socket.write_all(&init).unwrap();assert_eq!(reply(&mut read),count as i64);
    println!("{{\"commands\":{},\"seconds\":{},\"commands_per_second\":{},\"p50_us\":{},\"p99_us\":{},\"max_us\":{},\"batches\":{},\"initialization_ms\":{},\"first_batch_us\":{},\"lifecycle_seconds\":{}}}",commands,elapsed,commands as f64/elapsed,samples[samples.len()/2]as f64/1000.0,samples[(samples.len()-1)*99/100]as f64/1000.0,samples[samples.len()-1]as f64/1000.0,samples.len(),initialization_ms,first_batch_us,lifecycle.elapsed().as_secs_f64());
}
