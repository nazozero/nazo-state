#![allow(dead_code, unused_imports)]
#[path="../src/engine.rs"] mod engine;
#[path="../src/limits.rs"] mod limits;
#[path="../src/memory.rs"] mod memory;
#[path="../src/resp.rs"] mod resp;
use std::{hint::black_box,time::Instant};

fn thread_ns() -> u128 {
    let mut t=libc::timespec{tv_sec:0,tv_nsec:0};
    assert_eq!(unsafe{libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID,&mut t)},0);
    t.tv_sec as u128*1_000_000_000+t.tv_nsec as u128
}
fn main() {
    let n: usize=std::env::args().nth(1).unwrap().parse().unwrap();
    let db=memory::Memory::new(64);
    let mut fixtures=Vec::new();
    for i in 0..256u32 {
        let key=i.to_le_bytes();
        let mut value=[17;64]; value[60..].copy_from_slice(&key);
        let mut wire=b"*2\r\n$3\r\nGET\r\n$4\r\n".to_vec();
        wire.extend_from_slice(&key); wire.extend_from_slice(b"\r\n");
        let mut expected=b"$64\r\n".to_vec(); expected.extend_from_slice(&value); expected.extend_from_slice(b"\r\n");
        db.set(&key,&value); fixtures.push((wire,expected));
    }
    let mut de=resp::Decoder::default();
    let mut reply=Vec::with_capacity(128);
    let mut run=|n| {
        for i in 0..n {
            let (wire,expected): &(Vec<u8>,Vec<u8>)=&fixtures[i&255];
            let wire=black_box(wire.as_slice());
            match de.parse(wire).unwrap() {
                Some(resp::Frame::Command(end))=>assert_eq!(end,wire.len()),
                _=>panic!("unexpected frame"),
            }
            assert!(!engine::execute_with_get(black_box(&db),de.command(wire),&mut reply,|out,v| { resp::bulk(out,v); }).unwrap());
            assert_eq!(black_box(&reply),expected);
            de.consumed(0); reply.clear();
        }
    };
    run(20_000);
    let t=thread_ns(); let wall=Instant::now();
    run(n);
    println!("{n} {} {}",thread_ns()-t,wall.elapsed().as_nanos());
}
