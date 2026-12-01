#[allow(dead_code)]
#[path = "../src/engine.rs"]
mod engine;
#[allow(dead_code)]
#[path = "../src/resp.rs"]
mod resp;

use engine::{Engine, Memory, Sync as Durable};
use nazo_state::Change;
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, Ordering};

const WIRE: &[u8] = b"*5\r\n$4\r\nMGET\r\n$1\r\nb\r\n$1\r\na\r\n$1\r\nx\r\n$1\r\nb\r\n";

fn expected(v: u8) -> Vec<u8> {
    let mut out = b"*4\r\n$1\r\n?\r\n$1\r\n?\r\n$-1\r\n$1\r\n?\r\n".to_vec();
    for byte in &mut out {
        if *byte == b'?' {
            *byte = v;
        }
    }
    out
}

fn put(v: u8) -> [Change<Vec<u8>>; 2] {
    std::array::from_fn(|_| Change::Put {
        value: vec![v],
        expires_at: None,
    })
}

fn snapshot(db: &impl Engine, decoder: &resp::Decoder, out: &mut Vec<u8>) {
    out.clear();
    assert!(!engine::execute(db, decoder.command(WIRE), out).unwrap());
}

fn race(db: &impl Engine, write: impl Fn(u8) + std::marker::Sync, count: usize, mode: &str) {
    let ready = Barrier::new(2);
    let done = AtomicBool::new(false);
    let mut decoder = resp::Decoder::default();
    assert!(matches!(decoder.parse(WIRE), Ok(Some(resp::Frame::Command(n))) if n == WIRE.len()));
    let alternatives = [expected(0), expected(1)];
    let mut reads = [0u64; 2];
    let mut out = Vec::new();
    write(0);
    std::thread::scope(|threads| {
        threads.spawn(|| {
            ready.wait();
            for i in 1..=count {
                write((i % 2) as u8);
                if i % 31 == 0 {
                    // Leave some committed generations visible to a contending reader.
                    std::thread::sleep(std::time::Duration::from_micros(80));
                }
            }
            done.store(true, Ordering::Release);
        });
        ready.wait();
        while !done.load(Ordering::Acquire) {
            snapshot(db, &decoder, &mut out);
            let generation = alternatives
                .iter()
                .position(|bytes| bytes == &out)
                .expect("torn/missing/out-of-order response");
            reads[generation] += 1;
        }
    });
    assert!(reads.iter().all(|n| *n > 0));
    snapshot(db, &decoder, &mut out);
    assert_eq!(out, alternatives[count % 2]);
    println!("{mode},{count},{},{}", reads[0], reads[1]);
}

fn main() {
    let path = std::env::args_os().nth(1).expect("fresh durable directory");
    assert!(!std::path::Path::new(&path).exists());
    let db = Memory::with_shards(0, 64);
    let keys = || [b"a".to_vec(), b"b".to_vec()];
    race(
        &db,
        |v| db.transaction(keys(), |_| (put(v), ())).unwrap(),
        50_001,
        "memory",
    );
    let db = Durable::open_with_shards_and_clock(&path, 64, engine::clock()).unwrap();
    race(
        &db,
        |v| db.transaction(keys(), |_| (put(v), ())).unwrap(),
        513,
        "sync",
    );
    drop(db);
    let db = Durable::open_with_shards_and_clock(path, 64, engine::clock()).unwrap();
    let mut decoder = resp::Decoder::default();
    assert!(decoder.parse(WIRE).unwrap().is_some());
    let mut out = Vec::new();
    snapshot(&db, &decoder, &mut out);
    assert_eq!(out, expected(1));
    println!("reopen,1,0,1");
}
