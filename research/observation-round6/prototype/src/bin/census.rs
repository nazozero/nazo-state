//! Separate logical counters. These are not hardware event measurements.
use observation_map::{FastBuild, Map, mix};
use std::hash::{Hash, Hasher};

fn snapshot<K: Hash + Eq, const MODE: u8>(
    map: &Map<K, [u64; 4], FastBuild, MODE, true>,
    scenario: &str,
    requested_n: usize,
) {
    let f = map.footprint();
    let s = map.stats();
    assert_eq!(f.main_nodes + f.spill_nodes, f.live_nodes);
    assert_eq!(f.color_counts.iter().sum::<usize>(), f.live_nodes);
    println!(
        concat!(
            "{{\"kind\":\"census\",\"mode\":{},\"scenario\":\"{}\",\"requested_n\":{},\"len\":{},",
            "\"directory_bytes\":{},\"raw_slab_bytes\":{},\"slab_count\":{},\"stride\":{},",
            "\"main_nodes\":{},\"spill_nodes\":{},\"origin_bits\":{},\"current_bits\":{},",
            "\"projected_routes\":{},\"native_hash_routes\":{},\"source_index_routes\":{},\"spill_promotions\":{},",
            "\"rebuilds\":{},\"color_counts\":{:?}}}"
        ),
        MODE,
        scenario,
        requested_n,
        f.live_nodes,
        f.directory_bytes,
        f.arena_bytes,
        f.slab_count,
        f.stride,
        f.main_nodes,
        f.spill_nodes,
        f.origin_bits,
        f.current_bits,
        s.projected_routes,
        s.native_hash_routes,
        s.source_index_routes,
        s.survivor_moves,
        s.rebuilds,
        f.color_counts
    );
}

#[derive(Eq, PartialEq)]
struct Collision(u64);
impl Hash for Collision {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(0x8f7a);
    }
}

fn run<const MODE: u8>(n: usize) {
    {
        let mut map = Map::<_, _, _, MODE, true>::with_capacity_and_hasher(n, FastBuild);
        for id in 0..n as u64 {
            map.insert(mix(id), [id; 4]);
        }
        snapshot(&map, "reserved", n);
        map.reserve(2 * n);
        snapshot(&map, "reserve2", n);
        map.reserve(4 * n);
        snapshot(&map, "reserve4", n);
        for id in 0..(n / 2) as u64 {
            assert_eq!(map.remove(&mix(id)), Some((mix(id), [id; 4])));
        }
        snapshot(&map, "after_remove_half", n);
        map.shrink_to_fit();
        snapshot(&map, "half_shrink", n);
        for id in (n / 2) as u64..n as u64 {
            assert_eq!(map.get(&mix(id)), Some(&[id; 4]));
        }
    }
    {
        let mut map = Map::<_, _, _, MODE, true>::with_capacity_and_hasher(0, FastBuild);
        for id in 0..n as u64 {
            map.insert(mix(id), [id; 4]);
        }
        snapshot(&map, "grow", n);
        for id in 0..n as u64 {
            assert_eq!(map.get(&mix(id)), Some(&[id; 4]));
        }
    }
    {
        let mut map = Map::<_, _, _, MODE, true>::with_capacity_and_hasher(512, FastBuild);
        for key in 0..512 {
            map.insert(Collision(key), [key; 4]);
        }
        snapshot(&map, "collision512", 512);
        for key in 1..512 {
            map.remove(&Collision(key)).unwrap();
        }
        map.shrink_to_fit();
        snapshot(&map, "collision_one_survivor", 512);
        assert_eq!(map.get(&Collision(0)), Some(&[0; 4]));
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mode: u8 = args.get(1).expect("mode").parse().unwrap();
    let n: usize = args.get(2).expect("n").parse().unwrap();
    assert!(n > 0);
    match mode {
        0 => run::<0>(n),
        1 => run::<1>(n),
        2 => run::<2>(n),
        3 => run::<3>(n),
        _ => panic!("mode"),
    }
}
