use super::{Record, Shard, Store};
use hashbrown::HashTable;
use std::hash::Hash;
use std::mem::{align_of, size_of};
use std::time::Instant;

#[test]
fn native_and_service_bucket_layout() {
    fn sample(label: &str) {
        let bytes = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let get = |text: &str, name: &str| -> u64 {
            text.lines().find_map(|l| l.strip_prefix(name)).unwrap()
                .split_whitespace().next().unwrap().parse().unwrap()
        };
        println!("rss_pss,{label},{},{}", get(&status, "VmRSS:"), get(&bytes, "Pss:"));
    }
    fn keys(i: u64) -> [u8;16] {
        let mut k = *b"nazo-key00000000";
        k[8..].copy_from_slice(&i.to_le_bytes());
        k
    }
    fn measure<K: Hash + Eq, V>(
        n: usize,
        shards: usize,
        reserve: bool,
        make: impl Fn(usize) -> (K, V),
    ) {
        println!(
            "layout,{},{},{},{},{},{},{}",
            size_of::<K>(), size_of::<V>(), size_of::<Instant>(), size_of::<Option<Instant>>(),
            size_of::<Record<K,V>>(), align_of::<Record<K,V>>(), size_of::<Shard<K,V>>()
        );
        sample("startup");
        let clock=Instant::now();
        let db = Store::with_shards(if reserve { n } else { 0 }, shards);
        sample("after_store");
        for i in 0..n {
            let (k,v)=make(i);
            assert!(db.insert(k,v).is_none());
        }
        let elapsed=clock.elapsed().as_nanos();
        sample("prefilled");
        let mut live=0usize;
        let mut buckets=0usize;
        let mut nonempty=0usize;
        for shard in &db.shards {
            let table=shard.0.read();
            let e: &HashTable<Record<K,V>> = &table.entries;
            live += e.len();
            if e.num_buckets()>1 {
                buckets += e.num_buckets();
                nonempty += 1;
            }
        }
        assert_eq!(live,n);
        let bytes=size_of::<Record<K,V>>();
        // This locked x86_64 build uses SSE2 hashbrown's 16-byte control group.
        // Tested K/V representations have alignment <= 16. Excludes allocator rounding.
        let bucket_array_bytes=buckets*bytes;
        let control_array_bytes=buckets+16*nonempty;
        println!("buckets,{live},{buckets},{nonempty},{bucket_array_bytes},{control_array_bytes},{},{elapsed}",buckets-live);
    }
    let n=std::env::var("LAYOUT_KEYS").unwrap().parse().unwrap();
    let shards=std::env::var("LAYOUT_SHARDS").unwrap().parse().unwrap();
    let reserve=std::env::var("LAYOUT_RESERVE").unwrap()=="1";
    let name=std::env::var("LAYOUT_TYPE").unwrap();
    println!("settings,{name},{n},{shards},{reserve}");
    match name.as_str() {
        "native_vec" => measure(n,shards,reserve,|i| (keys(i as u64), vec![i as u8;64])),
        "native_box" => measure(n,shards,reserve,|i| (keys(i as u64), Box::new([i as u8;64]) as Box<[u8]>)),
        "native_inline" => measure(n,shards,reserve,|i| (keys(i as u64), [i as u8;64])),
        "service_vec" => measure(n,shards,reserve,|i| (keys(i as u64).to_vec(), vec![i as u8;64])),
        "service_box" => measure(n,shards,reserve,|i| (Box::new(keys(i as u64)) as Box<[u8]>, Box::new([i as u8;64]) as Box<[u8]>)),
        _ => panic!("unknown probe representation"),
    }
}
