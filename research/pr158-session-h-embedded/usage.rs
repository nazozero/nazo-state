use nazo_state::ByteStore;
use std::{hint::black_box, time::Instant};

fn main() {
    let name = std::env::args().nth(1).unwrap();
    let round = std::env::args().nth(2).unwrap();
    for shards in [1, 8, 256, 1024] {
        let store = ByteStore::new(shards);
        for i in 0..8192u64 {
            store.set(&i.to_le_bytes(), &[0u8; 64]);
        }
        let usage = store.memory_usage();
        assert_eq!((usage.keys, usage.payload_bytes), (8192, 8192 * 72));
        assert!(usage.peak_bytes >= usage.allocated_bytes);
        let work = 262144;
        let start = Instant::now();
        for _ in 0..work {
            black_box(black_box(&store).memory_usage());
        }
        let ns = start.elapsed().as_nanos();
        println!(
            "{{\"arm\":\"{name}\",\"r\":{round},\"shards\":{shards},\"work\":{work},\"ns\":{ns},\"allocated\":{}}}",
            usage.allocated_bytes
        );
    }
}
