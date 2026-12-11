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
    let mut headers = vec![[0; 24]; values.len()];
    let mut prefix = [0; 24];
    let mut parts = Vec::with_capacity(1 + 2 * values.len() + usize::from(!values.is_empty()));
    parts.push(IoSlice::new(resp::numeric_line(
        &mut prefix,
        b'*',
        values.len() as i64,
    )));
    // Join each interior bulk terminator to the next header. Payload slices
    // remain borrowed, and only the final bulk needs its own terminator slice.
    let mut previous_bulk = false;
    for (value, header) in values.iter().zip(&mut headers) {
        if let Some(value) = value {
            let bytes = value.as_ref();
            let mut start =
                header.len() - resp::numeric_line(header, b'$', bytes.len() as i64).len();
            if previous_bulk {
                // Preflight bounds lengths to MAX_BULK, leaving at least two
                // bytes before the numeric header in its existing slot.
                start -= 2;
                header[start..start + 2].copy_from_slice(b"\r\n");
            }
            parts.push(IoSlice::new(&header[start..]));
            parts.push(IoSlice::new(bytes));
            previous_bulk = true;
        } else {
            let nil: &[u8] = match (previous_bulk, version) {
                (true, resp_codec::RespVersion::Resp2) => b"\r\n$-1\r\n",
                (true, resp_codec::RespVersion::Resp3) => b"\r\n_\r\n",
                (false, _) => resp::nil(version),
            };
            parts.push(IoSlice::new(nil));
            previous_bulk = false;
        }
    }
    if previous_bulk {
        parts.push(IoSlice::new(b"\r\n"));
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

static PAYLOAD: [u8; 128] = [0xa5; 128];

struct ProbeSink {
    iov_limit: usize,
    calls: usize,
    offered_bytes: usize,
    accepted_bytes: usize,
    pieces: usize,
    borrowed_nonempty: usize,
    borrowed_empty: usize,
    checksum: u64,
}

impl Write for ProbeSink {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        unreachable!()
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn write_vectored(&mut self, slices: &[io::IoSlice<'_>]) -> io::Result<usize> {
        // No sink allocation or payload copy is included in the allocation
        // window. Only the production pending-buffer fallback may own bytes.
        let slices = std::hint::black_box(slices);
        for (index, slice) in slices.iter().enumerate() {
            self.offered_bytes += slice.len();
            if index < self.iov_limit {
                self.accepted_bytes += slice.len();
            }
            if slice.len() == PAYLOAD.len() && std::ptr::eq(slice.as_ptr(), PAYLOAD.as_ptr()) {
                self.borrowed_nonempty += 1;
            }
            if slice.is_empty() {
                self.borrowed_empty += 1;
            }
            if let (Some(first), Some(last)) = (slice.first(), slice.last()) {
                self.checksum = self
                    .checksum
                    .wrapping_add(u64::from(*first) + u64::from(*last));
            }
        }
        self.calls += 1;
        self.pieces = slices.len();
        Ok(self.accepted_bytes)
    }
}

fn main() {
    use std::mem::size_of;
    println!(
        "{{\"kind\":\"layout\",\"usize\":{},\"io_slice\":{},\"vec_headers\":{},\"vec_parts\":{},\"prefix\":24,\"compiler_stack_frame_measured\":false}}",
        size_of::<usize>(),
        size_of::<io::IoSlice<'_>>(),
        size_of::<Vec<[u8; 24]>>(),
        size_of::<Vec<io::IoSlice<'_>>>(),
    );
    for n in [0, 1, 4, 8, 9, 16, 32, 256, 340, 341, 342, 400, 511, 512] {
        for shape in ["dense", "empty", "mixed", "alternating_null", "missing"] {
            let values: Vec<Option<&[u8]>> = (0..n)
                .map(|index| match shape {
                    "dense" => Some(PAYLOAD.as_slice()),
                    "empty" => Some(b"".as_slice()),
                    "mixed" => match index % 3 {
                        0 => Some(PAYLOAD.as_slice()),
                        1 => None,
                        _ => Some(b"".as_slice()),
                    },
                    "alternating_null" => (index % 2 == 0).then_some(PAYLOAD.as_slice()),
                    "missing" => None,
                    _ => unreachable!(),
                })
                .collect();
            let nonempty = values
                .iter()
                .flatten()
                .filter(|value| !value.is_empty())
                .count();
            let empty = values
                .iter()
                .flatten()
                .filter(|value| value.is_empty())
                .count();
            for version in [
                resp_codec::RespVersion::Resp2,
                resp_codec::RespVersion::Resp3,
            ] {
                let size = resp::array_size_version(&values, version).unwrap();
                let mut frame = Vec::new();
                resp::bulk_array_version(&mut frame, &values, version);
                assert_eq!(size, frame.len());
                for iov_limit in [usize::MAX, 1024] {
                    let mut sink = ProbeSink {
                        iov_limit,
                        calls: 0,
                        offered_bytes: 0,
                        accepted_bytes: 0,
                        pieces: 0,
                        borrowed_nonempty: 0,
                        borrowed_empty: 0,
                        checksum: 0,
                    };
                    let mut pending = Vec::new();
                    for count in [&ALLOC, &ZEROED, &REALLOC, &DEALLOC, &REQUESTED, &RELEASED] {
                        count.store(0, Ordering::Relaxed);
                    }
                    ENABLED.store(true, Ordering::SeqCst);
                    let result = send_large_array(
                        std::hint::black_box(&mut sink),
                        std::hint::black_box(&mut pending),
                        std::hint::black_box(values.as_slice()),
                        std::hint::black_box(size),
                        version,
                    );
                    ENABLED.store(false, Ordering::SeqCst);
                    let counts = [&ALLOC, &ZEROED, &REALLOC, &DEALLOC, &REQUESTED, &RELEASED]
                        .map(|counter| counter.load(Ordering::Relaxed));
                    result.unwrap();
                    assert_eq!(sink.calls, 1);
                    assert_eq!(sink.offered_bytes, size);
                    assert_eq!(sink.borrowed_nonempty, nonempty);
                    assert_eq!(sink.borrowed_empty, empty);
                    assert_eq!(pending, frame[sink.accepted_bytes..]);
                    println!(
                        "{{\"kind\":\"allocation\",\"n\":{},\"shape\":\"{}\",\"resp\":{},\"iov_limit\":{},\"alloc\":{},\"alloc_zeroed\":{},\"realloc\":{},\"dealloc\":{},\"requested_bytes\":{},\"released_bytes\":{},\"wire_bytes\":{},\"accepted_bytes\":{},\"pieces\":{},\"borrowed_nonempty\":{},\"borrowed_empty\":{},\"pending_len\":{},\"pending_capacity\":{},\"checksum\":{}}}",
                        n,
                        shape,
                        if version == resp_codec::RespVersion::Resp2 {
                            2
                        } else {
                            3
                        },
                        iov_limit,
                        counts[0],
                        counts[1],
                        counts[2],
                        counts[3],
                        counts[4],
                        counts[5],
                        sink.offered_bytes,
                        sink.accepted_bytes,
                        sink.pieces,
                        sink.borrowed_nonempty,
                        sink.borrowed_empty,
                        pending.len(),
                        pending.capacity(),
                        std::hint::black_box(sink.checksum),
                    );
                }
            }
        }
    }
}
