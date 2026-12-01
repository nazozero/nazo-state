// Compile next to, or pass paths to, the unchanged candidate engine.rs and resp.rs.
// Usage from repo root is in the audit report. NAZO_SERVICE_SRC is an absolute directory.
#[allow(dead_code)]
mod resp { include!(concat!(env!("NAZO_SERVICE_SRC"), "/resp.rs")); }
#[allow(dead_code)]
mod engine { include!(concat!(env!("NAZO_SERVICE_SRC"), "/engine.rs")); }

use engine::{Engine, Memory};
use nazo_state::{Change, EntryRef};
use std::cell::Cell;
use std::io;
use std::time::{Duration, Instant};

struct PausedRead {
    inner: Memory,
    deadline: Instant,
    reads: Cell<usize>,
}

impl Engine for PausedRead {
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&Vec<u8>>) -> R) -> io::Result<R> {
        let ordinal = self.reads.get() + 1;
        self.reads.set(ordinal);
        let value = self.inner.get(key, |value| {
            assert_eq!(value.is_some(), ordinal == 1);
            f(value)
        })?;
        if ordinal == 1 {
            // A scheduling gap between lookups. The key is never rewritten.
            std::thread::sleep(self.deadline.saturating_duration_since(Instant::now())
                + Duration::from_millis(1));
        }
        Ok(value)
    }
    fn update<R>(&self, _: Vec<u8>, _: impl FnOnce(Option<EntryRef<'_, Vec<u8>>>) -> (Change<Vec<u8>>, R)) -> io::Result<R> { unreachable!() }
    fn put(&self, _: Vec<u8>, _: Vec<u8>, _: Option<Instant>) -> io::Result<()> { unreachable!() }
    fn take(&self, _: &[u8]) -> io::Result<Option<Vec<u8>>> { unreachable!() }
    fn expire(&self, _: &[u8], _: Option<Instant>) -> io::Result<bool> { unreachable!() }
    fn sweep(&self) -> io::Result<()> { unreachable!() }
}

fn main() {
    let wire = b"*3\r\n$6\r\nEXISTS\r\n$1\r\nk\r\n$1\r\nk\r\n";
    let mut decoder = resp::Decoder::default();
    assert_eq!(decoder.parse(wire), Ok(Some(wire.len())));
    let inner = Memory::with_shards(0, 64);
    let deadline = Instant::now() + Duration::from_millis(100);
    inner.put(b"k".to_vec(), b"v".to_vec(), Some(deadline)).unwrap();
    let store = PausedRead { inner, deadline, reads: Cell::new(0) };
    let mut reply = Vec::new();
    assert!(!engine::execute(&store, decoder.command(wire), &mut reply).unwrap());
    assert_eq!(store.reads.get(), 2);
    assert_eq!(reply, b":1\r\n");
    println!("EXISTS k k at one visibility instant would be 0 or 2; observed 1 over 2 native reads");
}
