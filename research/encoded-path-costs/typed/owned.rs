use nazo_state::{Codec, NazoState};
use std::hint::black_box;
use std::io;
use std::time::Instant;

struct Key(Vec<u8>);
impl Codec for Key {
    type Encoded<'a> = Vec<u8>;
    type View<'a> = &'a [u8];
    fn encode(&self) -> io::Result<Vec<u8>> {
        let mut wire = Vec::with_capacity(1 + self.0.len());
        wire.push(1);
        wire.extend_from_slice(&self.0);
        Ok(wire)
    }
    fn decode(bytes: &[u8]) -> io::Result<&[u8]> {
        bytes
            .strip_prefix(&[1])
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))
    }
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let width: usize = a[1].parse().unwrap();
    let count: usize = a[2].parse().unwrap();
    let reps: usize = a[3].parse().unwrap();
    let db = NazoState::new();
    let store = db.collection::<Key, u64>("records");
    let keys: Vec<_> = (0..count).map(|i| Key(vec![i as u8; width])).collect();
    let refs: Vec<_> = keys.iter().collect();
    let mut expected = 0;
    for (i, k) in keys.iter().enumerate() {
        if i % 3 != 2 {
            store.set(k, &(i as u64 + 1)).unwrap();
            expected += i as u64 + 1;
        }
    }
    let batch = || {
        store
            .read_many(black_box(&refs), |s| {
                let mut sum = 0;
                for i in 0..s.len() {
                    sum += s.get(i)?.unwrap_or(0);
                }
                Ok(sum)
            })
            .unwrap()
    };
    for _ in 0..100 {
        assert_eq!(batch(), expected);
    }
    let mut sum = 0;
    let start = Instant::now();
    for _ in 0..reps {
        sum += batch();
    }
    let ns = start.elapsed().as_nanos();
    assert_eq!(sum, expected * reps as u64);
    println!("{ns}");
}
