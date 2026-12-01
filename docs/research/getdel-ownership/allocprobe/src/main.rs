use kevy_embedded::{Config, Store as Kevy};
use nazo_state::Store;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

const TRIALS: usize = 4096;
type Key = [u8; 16];

#[derive(Clone, Copy, Default)]
struct Counts {
    alloc: u64,
    realloc: u64,
    free: u64,
    freed_bytes: u64,
}

thread_local! {
    static COUNTERS: Cell<Option<Counts>> = const { Cell::new(None) };
}

struct CountingAllocator;
#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[inline]
fn count(f: impl FnOnce(&mut Counts)) {
    COUNTERS.with(|c| {
        if let Some(mut counts) = c.get() {
            f(&mut counts);
            c.set(Some(counts));
        }
    });
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count(|c| c.alloc += 1);
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        count(|c| c.alloc += 1);
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        count(|c| {
            c.free += 1;
            c.freed_bytes += l.size() as u64;
        });
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        count(|c| c.realloc += 1);
        unsafe { System.realloc(p, l, n) }
    }
}

fn measured<T>(f: impl FnOnce() -> T) -> (T, Counts) {
    COUNTERS.with(|c| {
        assert!(c.replace(Some(Counts::default())).is_none());
        let result = black_box(f());
        (result, c.replace(None).unwrap())
    })
}

enum Engine {
    Nazo(Store<Key, Vec<u8>>),
    Kevy(Kevy),
}

impl Engine {
    fn open(name: &str) -> Self {
        if name == "nazo" {
            Self::Nazo(Store::with_shards(0, 256))
        } else {
            let config = Config::default().with_shards(256).with_ttl_reaper_manual();
            Self::Kevy(Kevy::open(config).unwrap())
        }
    }

    fn seed(&self, k: Key, value: &[u8]) {
        match self {
            Self::Nazo(s) => {
                assert!(s.insert(k, value.to_vec()).is_none());
            }
            Self::Kevy(s) => {
                assert!(s.set(&k, value).unwrap());
            }
        }
    }

    fn resident_addr(&self, k: &Key) -> usize {
        match self {
            Self::Nazo(s) => s.read(k, |v| v.unwrap().as_ptr() as usize),
            Self::Kevy(s) => s.get_with(k, |v| v.unwrap().as_ptr() as usize).unwrap(),
        }
    }

    fn getdel(&self, k: &Key) -> Option<Vec<u8>> {
        match self {
            Self::Nazo(s) => s.remove(k),
            Self::Kevy(s) => s.getdel(k).unwrap(),
        }
    }

    fn del(&self, k: &Key) -> bool {
        match self {
            Self::Nazo(s) => s.remove(k).is_some(),
            Self::Kevy(s) => s.del(&[k]).unwrap() == 1,
        }
    }
}

fn merge(acc: &mut Counts, c: Counts) {
    acc.alloc += c.alloc;
    acc.realloc += c.realloc;
    acc.free += c.free;
    acc.freed_bytes += c.freed_bytes;
}

fn cell(engine: &str, size: usize, op: &str) {
    let db = Engine::open(engine);
    let keys: Vec<_> = (0..TRIALS as u128).map(u128::to_le_bytes).collect();
    let bytes = vec![0x6e; size];
    for &k in &keys {
        db.seed(k, &bytes);
    }
    let mut api = Counts::default();
    let mut consumer = Counts::default();
    let mut equal_ptr = 0;
    for k in &keys {
        let addr = db.resident_addr(k);
        match op {
            "getdel_hit" => {
                let (v, c) = measured(|| db.getdel(k));
                merge(&mut api, c);
                let v = v.unwrap();
                assert_eq!(v, bytes);
                equal_ptr += usize::from(v.as_ptr() as usize == addr);
                merge(&mut consumer, measured(|| drop(black_box(v))).1);
            }
            "del_hit" => {
                let (removed, c) = measured(|| db.del(k));
                assert!(removed);
                merge(&mut api, c);
            }
            "getdel_miss" => {
                assert!(db.del(k));
                let (v, c) = measured(|| db.getdel(k));
                assert!(v.is_none());
                merge(&mut api, c);
            }
            _ => unreachable!(),
        }
        assert!(db.getdel(k).is_none());
    }
    let same = if op == "getdel_hit" {
        equal_ptr.to_string()
    } else {
        "NA".into()
    };
    println!(
        "{engine},{size},{op},{TRIALS},{same},{},{},{},{},{},{},{},{}",
        api.alloc,
        api.realloc,
        api.free,
        api.freed_bytes,
        consumer.alloc,
        consumer.realloc,
        consumer.free,
        consumer.freed_bytes
    );
}

fn main() {
    println!(
        "engine,value_bytes,op,calls,resident_pointer_matches,api_alloc,api_realloc,api_free,api_freed_bytes,drop_alloc,drop_realloc,drop_free,drop_freed_bytes"
    );
    for engine in ["nazo", "kevy"] {
        for op in ["getdel_hit", "del_hit", "getdel_miss"] {
            cell(engine, 64, op);
        }
        // Positive control for a returned Vec built from Kevy's inline byte representation.
        cell(engine, 16, "getdel_hit");
    }
}
