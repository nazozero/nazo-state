//! Structural diagnostics only. No clocks or performance ranking.
#![forbid(unsafe_code)]

#[allow(dead_code)]
#[path = "../../../acceptance/closed/config.rs"]
mod config;
mod nazo;
mod placement;

fn main() {
    let config = config::Config::parse().expect("acceptance-compatible arguments");
    let data = config::Data::new(&config);
    for shards in [64, 256, 1024] {
        nazo::count_reads(&data, shards);
        placement::count_placement(&data, shards);
    }
    nazo::prove_collision_identity();
}
