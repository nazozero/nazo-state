use postcard::ser_flavors::Flavor;
use serde::{Serialize, Serializer};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[derive(Default)]
struct Calls {
    push: usize,
    extend: usize,
    bytes: usize,
}

impl Flavor for Calls {
    type Output = Self;

    fn try_push(&mut self, _: u8) -> postcard::Result<()> {
        self.push += 1;
        self.bytes += 1;
        Ok(())
    }

    fn try_extend(&mut self, data: &[u8]) -> postcard::Result<()> {
        self.extend += 1;
        self.bytes += data.len();
        Ok(())
    }

    fn finalize(self) -> postcard::Result<Self> {
        Ok(self)
    }
}

struct ByteView<'a>(&'a [u8]);

impl Serialize for ByteView<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(self.0)
    }
}

struct CountAllocator;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static REALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: CountAllocator = CountAllocator;

unsafe impl GlobalAlloc for CountAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        REALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.realloc(pointer, layout, size) }
    }
}

fn measure<T: Serialize>(value: &T) -> (Vec<u8>, Calls, usize, usize) {
    let calls = postcard::serialize_with_flavor(value, Calls::default()).unwrap();
    let allocation_before = ALLOCATIONS.load(Relaxed);
    let reallocation_before = REALLOCATIONS.load(Relaxed);
    let payload = postcard::to_stdvec(value).unwrap();
    let allocations = ALLOCATIONS.load(Relaxed) - allocation_before;
    let reallocations = REALLOCATIONS.load(Relaxed) - reallocation_before;
    (payload, calls, allocations, reallocations)
}

fn main() {
    println!("value_bytes\tpath\tpayload\tpush\textend\talloc\trealloc\tfinal_capacity");
    for size in [0, 1, 32, 64, 127, 128, 4096, 16383, 16384, 65536] {
        let value: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        let sequence = measure(&value);
        let bulk = measure(&ByteView(&value));
        assert_eq!(sequence.0, bulk.0);
        let (decoded, rest): (Vec<u8>, _) = postcard::take_from_bytes(&bulk.0).unwrap();
        assert_eq!(decoded, value);
        assert!(rest.is_empty());
        for (path, (wire, calls, alloc, realloc)) in [("vec", sequence), ("bytes", bulk)] {
            assert_eq!(calls.bytes, wire.len());
            println!(
                "{size}\t{path}\t{}\t{}\t{}\t{alloc}\t{realloc}\t{}",
                wire.len(),
                calls.push,
                calls.extend,
                wire.capacity()
            );
        }
    }

    let array = [7_u8; 32];
    let array_wire = postcard::to_stdvec(&array).unwrap();
    let bytes_wire = postcard::to_stdvec(&ByteView(&array)).unwrap();
    assert_eq!(array_wire.len(), 32);
    assert_eq!(bytes_wire.len(), 33);
    assert_ne!(array_wire, bytes_wire);

    // A type can expose AsRef<[u8]> and supply independent wire semantics.
    struct Versioned(Vec<u8>);
    impl AsRef<[u8]> for Versioned {
        fn as_ref(&self) -> &[u8] {
            &self.0
        }
    }
    impl Serialize for Versioned {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            (7_u8, &self.0).serialize(s)
        }
    }
    let versioned = Versioned(vec![1, 2, 3]);
    assert_ne!(
        postcard::to_stdvec(&versioned).unwrap(),
        postcard::to_stdvec(&ByteView(versioned.as_ref())).unwrap()
    );
}
