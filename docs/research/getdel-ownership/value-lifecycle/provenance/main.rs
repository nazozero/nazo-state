use kevy_embedded::{Config, Store as Kevy};
use nazo_state::Store;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Barrier;
use std::thread;

const N: usize = 4096;
const WORKERS: usize = 4;
const BYTES: usize = 64;
type Key = [u8; 16];

#[derive(Clone, Copy, Default)]
struct Events {
    // Bounded, allocation-free trace; overflow fails the run.
    alloc: [usize; 16],
    free: [usize; 16],
    allocations: usize,
    frees: usize,
    reallocations: usize,
}

thread_local! {
    static EVENTS: Cell<Option<Events>> = const { Cell::new(None) };
}
fn record(f: impl FnOnce(&mut Events)) {
    EVENTS.with(|events| {
        if let Some(mut e) = events.get() {
            f(&mut e);
            events.set(Some(e));
        }
    });
}
fn trace<T>(f: impl FnOnce() -> T) -> (T, Events) {
    EVENTS.with(|events| {
        assert!(events.replace(Some(Events::default())).is_none());
        let result = std::hint::black_box(f());
        let e = events.take().unwrap();
        assert!(e.allocations <= e.alloc.len() && e.frees <= e.free.len());
        (result, e)
    })
}
struct Counter;
#[global_allocator]
static ALLOC: Counter = Counter;
fn allocation(p: *mut u8, l: Layout) {
    record(|e| {
        if l.size() == BYTES && e.allocations < e.alloc.len() {
            e.alloc[e.allocations] = p as usize;
        }
        e.allocations += 1;
    });
}
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        allocation(p, l);
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(l) };
        allocation(p, l);
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        record(|e| {
            if l.size() == BYTES && e.frees < e.free.len() {
                e.free[e.frees] = p as usize;
            }
            e.frees += 1;
        });
        unsafe { System.dealloc(p, l) };
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        record(|e| e.reallocations += 1);
        unsafe { System.realloc(p, l, n) }
    }
}

enum Engine {
    Native(Store<Key, Vec<u8>>),
    ByteStore(Kevy),
}
impl Engine {
    fn resident(&self, key: &Key) -> usize {
        match self {
            Self::Native(s) => s.read(key, |v| v.unwrap().as_ptr() as usize),
            Self::ByteStore(s) => s.get_with(key, |v| v.unwrap().as_ptr() as usize).unwrap(),
        }
    }
    fn remove(&self, key: &Key) -> Option<Vec<u8>> {
        match self {
            Self::Native(s) => s.remove(key),
            Self::ByteStore(s) => s.getdel(key).unwrap(),
        }
    }
}
fn key(i: usize) -> Key {
    let mut k = [0; 16];
    k[..8].copy_from_slice(&(i as u64).to_le_bytes());
    k[8..].copy_from_slice(&(i as u64 ^ 0xa190_6f13_9cd7_22ab).to_le_bytes());
    k
}
fn payload(k: &Key) -> [u8; BYTES] {
    let mut bytes = [0x6e; BYTES];
    bytes[..16].copy_from_slice(k);
    bytes[16] = 0;
    bytes
}
// Count the virtual blocks containing payload starts; no pointers are dereferenced.
fn geometry(pointers: &[usize], block_bytes: usize) -> (usize, usize) {
    let mut ranges = std::collections::BTreeMap::new();
    for (part, chunk) in pointers.chunks_exact(N / WORKERS).enumerate() {
        for address in chunk {
            *ranges.entry(address / block_bytes).or_insert(0u8) |= 1 << part;
        }
    }
    (
        ranges.len(),
        ranges.values().filter(|mask| mask.count_ones() > 1).count(),
    )
}

fn run(label: &str, engine: Engine) {
    let mut pointers = Vec::with_capacity(N);
    let mut app_owned = 0;
    let mut set_owned = 0;
    let mut insert_allocs = 0;
    let mut insert_frees = 0;
    let mut insert_reallocs = 0;
    let mut bytes = vec![0x6e; BYTES];
    for i in 0..N {
        let k = key(i);
        bytes[..16].copy_from_slice(&k);
        bytes[16] = 0;
        let (app, insert) = match &engine {
            Engine::Native(s) => {
                let (owned, a) = trace(|| bytes.to_vec());
                let (old, t) = trace(|| s.insert(k, owned));
                assert!(old.is_none());
                (a, t)
            }
            Engine::ByteStore(s) => {
                let (ok, t) = trace(|| s.set(&k, &bytes).unwrap());
                assert!(ok);
                (Events::default(), t)
            }
        };
        let address = engine.resident(&k);
        assert_ne!(address, bytes.as_ptr() as usize);
        let in_app = app.alloc.contains(&address);
        let in_set = insert.alloc.contains(&address);
        assert_ne!(in_app, in_set);
        app_owned += usize::from(in_app);
        set_owned += usize::from(in_set);
        insert_allocs += insert.allocations;
        insert_frees += insert.frees;
        insert_reallocs += insert.reallocations;
        pointers.push(address);
    }
    let barrier = Barrier::new(WORKERS);
    let (removed, api_allocs, api_frees, api_reallocs) = thread::scope(|scope| {
        let mut handles = Vec::new();
        for (part, shard) in pointers.chunks_exact(N / WORKERS).enumerate() {
            let e = &engine;
            let b = &barrier;
            handles.push(scope.spawn(move || {
                let (mut allocs, mut frees, mut reallocs) = (0, 0, 0);
                b.wait();
                for (offset, &origin) in shard.iter().enumerate() {
                    let k = key(part * (N / WORKERS) + offset);
                    assert_eq!(e.resident(&k), origin);
                    let (v, events) = trace(|| e.remove(&k).unwrap());
                    assert!(!events.free.contains(&origin));
                    assert!(!events.alloc.contains(&origin));
                    allocs += events.allocations;
                    frees += events.frees;
                    reallocs += events.reallocations;
                    assert_eq!(v, payload(&k));
                    assert_eq!(v.as_ptr() as usize, origin);
                    let (_, drop_events) = trace(|| drop(v));
                    assert_eq!(
                        (
                            drop_events.allocations,
                            drop_events.reallocations,
                            drop_events.frees
                        ),
                        (0, 0, 1)
                    );
                    assert_eq!(drop_events.free[0], origin);
                    assert!(e.remove(&k).is_none());
                }
                (shard.len(), allocs, frees, reallocs)
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .fold((0, 0, 0, 0), |(n, a, f, r), (n2, a2, f2, r2)| {
                (n + n2, a + a2, f + f2, r + r2)
            })
    });
    assert_eq!(removed, N);
    let (blocks, shared_blocks) = geometry(&pointers, 64);
    let (pages, shared_pages) = geometry(&pointers, 4096);
    println!(
        "{label},{N},{app_owned},{set_owned},{insert_allocs},{insert_frees},{insert_reallocs},{api_allocs},{api_frees},{api_reallocs},{removed},{blocks},{shared_blocks},{pages},{shared_pages}"
    );
}

fn main() {
    println!(
        "engine,values,buf_alloc_in_app,buf_alloc_in_write,write_alloc_all,write_free_all,write_realloc_all,remove_alloc_all,remove_free_all,remove_realloc_all,same_address_freed_by_consumer,start_blocks_64,shared_start_blocks_64,start_pages_4096,shared_start_pages_4096"
    );
    match std::env::args().nth(1).as_deref() {
        Some("nazo") => run("nazo", Engine::Native(Store::with_shards(0, 256))),
        Some("kevy") => run(
            "kevy",
            Engine::ByteStore(
                Kevy::open(Config::default().with_shards(256).with_ttl_reaper_manual()).unwrap(),
            ),
        ),
        _ => panic!("expected nazo or kevy"),
    }
}
