//! External native consumer. All owned K/V inputs are constructed before the
//! bounded-stack thread starts. Each key and value embeds its payload inline.
use nazo_state::Store;
use std::borrow::Borrow;
use std::hash::{Hash, Hasher};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};

static CREATED: AtomicUsize = AtomicUsize::new(0);
static DROPPED: AtomicUsize = AtomicUsize::new(0);

struct Large<const N: usize> {
    id: u64,
    bytes: [u8; N],
}

impl<const N: usize> Large<N> {
    fn new(id: u64) -> Self {
        CREATED.fetch_add(1, Ordering::Relaxed);
        let tag = id.wrapping_mul(13) as u8;
        Self {
            id,
            bytes: [tag; N],
        }
    }

    fn verify(&self) {
        let bytes = black_box(&self.bytes);
        let tag = self.id.wrapping_mul(13) as u8;
        assert_eq!((bytes[0], bytes[N / 2], bytes[N - 1]), (tag, tag, tag));
    }
}
impl<const N: usize> Hash for Large<N> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state)
    }
}
impl<const N: usize> PartialEq for Large<N> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl<const N: usize> Eq for Large<N> {}
impl<const N: usize> Borrow<u64> for Large<N> {
    fn borrow(&self) -> &u64 {
        &self.id
    }
}
impl<const N: usize> Drop for Large<N> {
    fn drop(&mut self) {
        self.verify();
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}

fn exercise<const N: usize>(stack_bytes: usize, width: u64) {
    // Keep fixture construction and initial owned input allocation off the
    // limited stack; move only Vec handles to the worker.
    let initial: Vec<_> = (0..width)
        .map(|i| (Large::<N>::new(i), Large::<N>::new(i + 100)))
        .collect();
    let overwrite: Vec<_> = (0..width)
        .rev()
        .map(|i| (Large::<N>::new(i), Large::<N>::new(i + 200)))
        .collect();
    let duplicate: Vec<_> = (0..width)
        .map(|i| (Large::<N>::new(0), Large::<N>::new(i + 300)))
        .collect();
    let remove: Vec<_> = (0..width).rev().map(Large::<N>::new).collect();
    std::thread::Builder::new()
        .stack_size(stack_bytes)
        .spawn(move || {
            let store = Store::with_shards(0, 4);
            store.replace_many_owned(black_box(initial)).unwrap();
            for i in 0..width {
                store.read(&i, |x| {
                    let x = x.unwrap();
                    x.verify();
                    assert_eq!(x.id, i + 100);
                });
            }
            store.replace_many_owned(black_box(overwrite)).unwrap();
            store.replace_many_owned(black_box(duplicate)).unwrap();
            for i in 0..width {
                let expected = if i == 0 { 300 + width - 1 } else { 200 + i };
                store.read(&i, |x| {
                    let x = x.unwrap();
                    x.verify();
                    assert_eq!(x.id, expected);
                });
            }
            assert_eq!(
                store.remove_many_owned(black_box(remove)).unwrap(),
                width as usize
            );
            assert_eq!(store.resident_len(), 0);
        })
        .unwrap()
        .join()
        .unwrap();
    let created = CREATED.load(Ordering::Relaxed);
    let dropped = DROPPED.load(Ordering::Relaxed);
    assert_eq!(created, 7 * width as usize);
    assert_eq!(dropped, created);
    println!(
        "{{\"width\":{width},\"stack_bytes\":{stack_bytes},\"key_or_value_bytes\":{},\"created\":{created},\"dropped\":{dropped}}}",
        size_of::<Large<N>>()
    );
}

fn main() {
    let args: Vec<_> = std::env::args()
        .skip(1)
        .map(|s| s.parse::<usize>().unwrap())
        .collect();
    let [payload, stack, width] = args[..] else {
        panic!("payload bytes, worker stack bytes, width")
    };
    assert!((1..=64).contains(&width));
    match payload {
        16384 => exercise::<16384>(stack, width as u64),
        65536 => exercise::<65536>(stack, width as u64),
        _ => panic!("unsupported inline payload size"),
    }
}
