fn main() {
    let p = std::env::args_os().nth(1).unwrap();
    drop(nazo_state::DurableStore::open_parallel_with_shards(p, 16).unwrap());
}
