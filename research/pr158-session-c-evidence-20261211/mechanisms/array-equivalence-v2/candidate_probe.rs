#![allow(dead_code)]
use std::io::{self, Write};
#[path = "shared/limits.rs"] mod limits;
#[path = "shared/resp.rs"] mod resp;
mod resp_codec {
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RespVersion {
    #[default]
    Resp2,
    Resp3,
}
}
const RETAIN_BUFFER: usize = 2 * 1024 * 1024;
fn send_large_array<V: AsRef<[u8]> + ?Sized>(
    mut socket: impl Write,
    pending: &mut Vec<u8>,
    values: &[Option<&V>],
    size: usize,
    version: resp_codec::RespVersion,
) -> io::Result<()> {
    use std::io::IoSlice;

    debug_assert!(pending.is_empty());
    // Keep small reply directories within a bounded temporary stack budget.
    // Wider arrays retain the same heap-backed directory and send algorithm.
    let mut headers = smallvec::SmallVec::<[[u8; 24]; 8]>::with_capacity(values.len());
    headers.resize(values.len(), [0; 24]);
    let mut prefix = [0; 24];
    let mut parts = smallvec::SmallVec::<[IoSlice<'_>; 25]>::with_capacity(1 + 3 * values.len());
    parts.push(IoSlice::new(resp::numeric_line(
        &mut prefix,
        b'*',
        values.len() as i64,
    )));
    for (value, header) in values.iter().zip(&mut headers) {
        if let Some(value) = value {
            let bytes = value.as_ref();
            parts.push(IoSlice::new(resp::numeric_line(
                header,
                b'$',
                bytes.len() as i64,
            )));
            parts.push(IoSlice::new(bytes));
            parts.push(IoSlice::new(b"\r\n"));
        } else {
            parts.push(IoSlice::new(resp::nil(version)));
        }
    }
    let sent = match socket.write_vectored(&parts) {
        Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
        Ok(n) => n,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            0
        }
        Err(e) => return Err(e),
    };
    if sent < size {
        pending.reserve(size - sent);
        let mut rest = parts.as_mut_slice();
        IoSlice::advance_slices(&mut rest, sent);
        for part in rest {
            pending.extend_from_slice(part);
        }
    }
    Ok(())
}

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct AllocationCounter;
static ENABLED: AtomicBool = AtomicBool::new(false);
static ALLOC: AtomicUsize = AtomicUsize::new(0);
static ZEROED: AtomicUsize = AtomicUsize::new(0);
static REALLOC: AtomicUsize = AtomicUsize::new(0);
static DEALLOC: AtomicUsize = AtomicUsize::new(0);
static REQUESTED: AtomicUsize = AtomicUsize::new(0);
static RELEASED: AtomicUsize = AtomicUsize::new(0);

// This allocator is confined to this separate diagnostic executable. It does
// not alter the server, the linked native library or an embedding application.
unsafe impl GlobalAlloc for AllocationCounter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ENABLED.load(Ordering::Relaxed) {
            ALLOC.fetch_add(1, Ordering::Relaxed);
            REQUESTED.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if ENABLED.load(Ordering::Relaxed) {
            ZEROED.fetch_add(1, Ordering::Relaxed);
            REQUESTED.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if ENABLED.load(Ordering::Relaxed) {
            REALLOC.fetch_add(1, Ordering::Relaxed);
            REQUESTED.fetch_add(new_size, Ordering::Relaxed);
            RELEASED.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ENABLED.load(Ordering::Relaxed) {
            DEALLOC.fetch_add(1, Ordering::Relaxed);
            RELEASED.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: AllocationCounter = AllocationCounter;

#[derive(Default)]
struct FullSink {
    calls: usize,
    bytes: usize,
    pieces: usize,
    checksum: u64,
}
impl Write for FullSink {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> { unreachable!() }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
    fn write_vectored(&mut self, slices: &[io::IoSlice<'_>]) -> io::Result<usize> {
        // Keep construction and access observable without allocating or copying
        // the response payload into another buffer inside the measured window.
        let slices = std::hint::black_box(slices);
        let mut bytes = 0;
        for slice in slices {
            bytes += slice.len();
            if let (Some(first), Some(last)) = (slice.first(), slice.last()) {
                self.checksum = self.checksum.wrapping_add(u64::from(*first) + u64::from(*last));
            }
        }
        self.calls += 1;
        self.bytes += bytes;
        self.pieces += slices.len();
        Ok(bytes)
    }
}

fn main() {
    use std::mem::size_of;
    println!(
        "{{\"kind\":\"layout\",\"usize\":{},\"io_slice\":{},\"vec_headers\":{},\"vec_parts\":{},\"inline_headers\":{},\"inline_parts\":{},\"prefix\":24,\"compiler_stack_frame_measured\":false}}",
        size_of::<usize>(), size_of::<io::IoSlice<'_>>(),
        size_of::<Vec<[u8; 24]>>(), size_of::<Vec<io::IoSlice<'_>>>(),
        size_of::<smallvec::SmallVec<[[u8; 24]; 8]>>(),
        size_of::<smallvec::SmallVec<[io::IoSlice<'_>; 25]>>(),
    );
    static VALUE: [u8; 32 * 1024] = [0xa5; 32 * 1024];
    for n in [1, 4, 8, 9, 16, 32, 256] {
        let values = vec![Some(VALUE.as_slice()); n];
        for version in [resp_codec::RespVersion::Resp2, resp_codec::RespVersion::Resp3] {
            let size = resp::array_size_version(&values, version).unwrap();
            for repetition in 0..3 {
                let mut sink = FullSink::default();
                let mut pending = Vec::new();
                for count in [&ALLOC, &ZEROED, &REALLOC, &DEALLOC, &REQUESTED, &RELEASED] {
                    count.store(0, Ordering::Relaxed);
                }
                ENABLED.store(true, Ordering::SeqCst);
                let result = send_large_array(
                    std::hint::black_box(&mut sink),
                    std::hint::black_box(&mut pending),
                    std::hint::black_box(values.as_slice()),
                    std::hint::black_box(size), version,
                );
                ENABLED.store(false, Ordering::SeqCst);
                let counts = [&ALLOC, &ZEROED, &REALLOC, &DEALLOC, &REQUESTED, &RELEASED]
                    .map(|counter| counter.load(Ordering::Relaxed));
                result.unwrap();
                assert_eq!(sink.calls, 1);
                assert_eq!(sink.bytes, size);
                assert_eq!(sink.pieces, 1 + 3 * n);
                assert!(pending.is_empty());
                assert_eq!(pending.capacity(), 0);
                println!(
                    "{{\"kind\":\"allocation\",\"n\":{},\"resp\":{},\"repetition\":{},\"alloc\":{},\"alloc_zeroed\":{},\"realloc\":{},\"dealloc\":{},\"requested_bytes\":{},\"released_bytes\":{},\"wire_bytes\":{},\"checksum\":{}}}",
                    n, if version == resp_codec::RespVersion::Resp2 { 2 } else { 3 },
                    repetition, counts[0], counts[1], counts[2], counts[3],
                    counts[4], counts[5], sink.bytes, std::hint::black_box(sink.checksum),
                );
            }
        }
    }
}
