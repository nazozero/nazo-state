// Build as examples/ttl_layout.rs using the engine's own store and dependencies.
#[allow(dead_code)]
#[path = "../src/store.rs"]
mod store;
fn main() {
    use std::mem::{align_of, size_of};
    type V = Box<[u8; 64]>;
    println!("record_bytes,table_bytes,shard_bytes,shard_alignment");
    println!(
        "{},{},{},{}",
        size_of::<store::Record<usize, V>>(),
        size_of::<store::Table<usize, V>>(),
        size_of::<store::Shard<usize, V>>(),
        align_of::<store::Shard<usize, V>>()
    );
}
