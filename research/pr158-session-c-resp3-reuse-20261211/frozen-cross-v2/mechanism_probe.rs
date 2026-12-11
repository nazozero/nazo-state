//! Research executable only. Its allocator is not linked into product/tests.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

const RETAIN_BUFFER: usize = 2 * 1024 * 1024;
mod limits;
mod resp;
mod resp_codec;
mod reference_codec;

static ENABLED: AtomicBool = AtomicBool::new(false);
static ALLOC: AtomicUsize = AtomicUsize::new(0);
static ZEROED: AtomicUsize = AtomicUsize::new(0);
static REALLOC: AtomicUsize = AtomicUsize::new(0);
static DEALLOC: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);
static REALLOC_OLD: AtomicUsize = AtomicUsize::new(0);
static REALLOC_NEW: AtomicUsize = AtomicUsize::new(0);
static DEALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static FAILED: AtomicUsize = AtomicUsize::new(0);
static UNDERFLOW: AtomicBool = AtomicBool::new(false);

struct CountingSystem;
#[global_allocator]
static ALLOCATOR: CountingSystem = CountingSystem;

fn add_live(size: usize) {
    let live = LIVE.fetch_add(size, Relaxed) + size;
    PEAK.fetch_max(live, Relaxed);
}

fn remove_live(size: usize) {
    if LIVE.fetch_sub(size, Relaxed) < size { UNDERFLOW.store(true, Relaxed); }
}

unsafe impl GlobalAlloc for CountingSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if ENABLED.load(Relaxed) {
            if pointer.is_null() { FAILED.fetch_add(1, Relaxed); }
            else {
                ALLOC.fetch_add(1, Relaxed);
                ALLOC_BYTES.fetch_add(layout.size(), Relaxed);
                add_live(layout.size());
            }
        }
        pointer
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if ENABLED.load(Relaxed) {
            if pointer.is_null() { FAILED.fetch_add(1, Relaxed); }
            else {
                ALLOC.fetch_add(1, Relaxed);
                ZEROED.fetch_add(1, Relaxed);
                ALLOC_BYTES.fetch_add(layout.size(), Relaxed);
                add_live(layout.size());
            }
        }
        pointer
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let result = unsafe { System.realloc(pointer, layout, new_size) };
        if ENABLED.load(Relaxed) {
            if result.is_null() { FAILED.fetch_add(1, Relaxed); }
            else {
                REALLOC.fetch_add(1, Relaxed);
                REALLOC_OLD.fetch_add(layout.size(), Relaxed);
                REALLOC_NEW.fetch_add(new_size, Relaxed);
                remove_live(layout.size());
                add_live(new_size);
            }
        }
        result
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        if ENABLED.load(Relaxed) {
            DEALLOC.fetch_add(1, Relaxed);
            DEALLOC_BYTES.fetch_add(layout.size(), Relaxed);
            remove_live(layout.size());
        }
        unsafe { System.dealloc(pointer, layout) };
    }
}

#[derive(Clone, Copy, Default)]
struct Counts {
    alloc: usize, zeroed: usize, realloc: usize, dealloc: usize,
    alloc_bytes: usize, realloc_old: usize, realloc_new: usize, dealloc_bytes: usize,
    live: usize, peak: usize, failed: usize, underflow: bool,
}

fn snapshot() -> Counts {
    Counts {
        alloc: ALLOC.load(Relaxed), zeroed: ZEROED.load(Relaxed), realloc: REALLOC.load(Relaxed), dealloc: DEALLOC.load(Relaxed),
        alloc_bytes: ALLOC_BYTES.load(Relaxed), realloc_old: REALLOC_OLD.load(Relaxed), realloc_new: REALLOC_NEW.load(Relaxed), dealloc_bytes: DEALLOC_BYTES.load(Relaxed),
        live: LIVE.load(Relaxed), peak: PEAK.load(Relaxed), failed: FAILED.load(Relaxed), underflow: UNDERFLOW.load(Relaxed),
    }
}

fn begin() {
    assert!(!ENABLED.load(Relaxed));
    for value in [&ALLOC, &ZEROED, &REALLOC, &DEALLOC, &ALLOC_BYTES, &REALLOC_OLD, &REALLOC_NEW, &DEALLOC_BYTES, &LIVE, &PEAK, &FAILED] { value.store(0, Relaxed); }
    UNDERFLOW.store(false, Relaxed);
    ENABLED.store(true, Relaxed);
}

fn finish() -> Counts {
    let counts = snapshot();
    ENABLED.store(false, Relaxed);
    counts
}

fn check_counts(counts: Counts) {
    assert!(!counts.underflow);
    assert_eq!(counts.failed, 0);
    let balance = counts.alloc_bytes as i128 + counts.realloc_new as i128 - counts.realloc_old as i128 - counts.dealloc_bytes as i128;
    assert_eq!(balance, counts.live as i128);
}

fn hash_bytes(mut state: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes { state = (state ^ u64::from(byte)).wrapping_mul(1_099_511_628_211); }
    state
}
const HASH_START: u64 = 14_695_981_039_346_656_037;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Meaning {
    status: &'static str, used: usize, wire_bytes: usize, argc: usize,
    payload_bytes: usize, wire_hash: u64, argument_hash: u64,
}

fn meaning(wire: &[u8], used: usize, args: resp::Args<'_>) -> Meaning {
    let mut payload_bytes = 0;
    let mut argument_hash = HASH_START;
    for index in 0..args.len() {
        let value = args.at(index);
        payload_bytes += value.len();
        argument_hash = hash_bytes(argument_hash, &(value.len() as u64).to_le_bytes());
        argument_hash = hash_bytes(argument_hash, value);
    }
    Meaning { status: "ok", used, wire_bytes: wire.len(), argc: args.len(), payload_bytes, wire_hash: hash_bytes(HASH_START, wire), argument_hash }
}

fn drive<T, E>(input: &[u8], step: usize, mut call: impl FnMut(&[u8]) -> Result<Option<T>, E>) -> Result<Option<T>, E> {
    let mut end = if step == 0 { input.len() } else { step.min(input.len()) };
    loop {
        let result = call(&input[..end]);
        if !matches!(&result, Ok(None)) || end == input.len() { return result; }
        end = (end + step).min(input.len());
    }
}

#[derive(Clone, Copy)]
struct Record { meaning: Meaning, normalized: Counts, ready: Counts, released: Counts }

fn parent(input: &[u8], step: usize) -> Record {
    begin();
    let mut decoder = Some(Box::<reference_codec::Decoder>::default());
    let result = drive(input, step, |prefix| decoder.as_mut().unwrap().normalize_request(prefix, reference_codec::RespVersion::Resp3));
    let normalized = snapshot();
    let (observed, ready) = match result {
        Ok(Some((wire, used))) => {
            let mut parser = resp::Decoder::default();
            assert!(matches!(parser.parse(&wire), Ok(Some(resp::Frame::Command(end))) if end == wire.len()));
            drop(decoder.take());
            let ready = snapshot();
            let observed = meaning(&wire, used, parser.command(&wire));
            drop(parser);
            drop(wire);
            (observed, ready)
        }
        Ok(None) => {
            drop(decoder.take());
            (Meaning { status: "incomplete", ..Meaning::default() }, snapshot())
        }
        Err(error) => {
            let status = match error { reference_codec::CodecError::Limit => "limit", reference_codec::CodecError::Invalid(message) => message };
            drop(decoder.take());
            (Meaning { status, ..Meaning::default() }, snapshot())
        }
    };
    drop(decoder);
    let released = finish();
    Record { meaning: observed, normalized, ready, released }
}

fn candidate(input: &[u8], step: usize) -> Record {
    begin();
    let mut decoder = Some(Box::<resp_codec::Decoder>::default());
    let result = drive(input, step, |prefix| decoder.as_mut().unwrap().normalize_command(prefix, resp_codec::RespVersion::Resp3));
    let normalized = snapshot();
    let (observed, ready) = match result {
        Ok(Some((request, used))) => {
            drop(decoder.take());
            let ready = snapshot();
            let observed = meaning(&request.wire, used, resp::Args::from_spans(&request.wire, &request.spans));
            drop(request);
            (observed, ready)
        }
        Ok(None) => {
            drop(decoder.take());
            (Meaning { status: "incomplete", ..Meaning::default() }, snapshot())
        }
        Err(error) => {
            let status = match error { resp_codec::CodecError::Limit => "limit", resp_codec::CodecError::Invalid(message) => message };
            drop(decoder.take());
            (Meaning { status, ..Meaning::default() }, snapshot())
        }
    };
    drop(decoder);
    let released = finish();
    Record { meaning: observed, normalized, ready, released }
}

#[derive(Clone, Copy)]
enum Shape { Plain, Attribute, AttributeLarge(usize), ArgumentAttributes, Streamed, Chunked, Mixed }
#[derive(Clone, Copy)]
struct Case { label: &'static str, argc: usize, shape: Shape, legal: bool }

fn bulk(output: &mut Vec<u8>, bytes: &[u8]) {
    use std::io::Write;
    write!(output, "${}\r\n", bytes.len()).unwrap();
    output.extend_from_slice(bytes);
    output.extend_from_slice(b"\r\n");
}

fn wire(case: Case) -> Vec<u8> {
    use std::io::Write;
    let mut output = Vec::new();
    if matches!(case.shape, Shape::Attribute | Shape::AttributeLarge(_) | Shape::Mixed) { output.extend_from_slice(b"|0\r\n"); }
    let streamed = matches!(case.shape, Shape::Streamed | Shape::Mixed);
    if streamed { output.extend_from_slice(b"*?\r\n"); }
    else { write!(output, "*{}\r\n", case.argc).unwrap(); }
    for index in 0..case.argc {
        if matches!(case.shape, Shape::ArgumentAttributes | Shape::Mixed) { output.extend_from_slice(b"|0\r\n"); }
        if index == 0 { bulk(&mut output, if case.argc == 2 { b"GET" } else { b"MGET" }); }
        else if index == 1 && let Shape::AttributeLarge(size) = case.shape {
            write!(output, "${size}\r\n").unwrap();
            output.resize(output.len() + size, b'x');
            output.extend_from_slice(b"\r\n");
        }
        else if matches!(case.shape, Shape::Chunked | Shape::Mixed) { output.extend_from_slice(b"$?\r\n;1\r\n\xff\r\n;1\r\n\0\r\n;1\r\nk\r\n;0\r\n"); }
        else { bulk(&mut output, b"k"); }
    }
    if streamed { output.extend_from_slice(b".\r\n"); }
    output
}

fn print_counts(case: Case, arm: &str, input_bytes: usize, step: usize, stage: &str, record: Record, counts: Counts) {
    let value = record.meaning;
    println!("{{\"case\":\"{}\",\"arm\":\"{}\",\"stage\":\"{}\",\"prefix_step\":{},\"raw_input_bytes\":{},\"legal\":{},\"status\":\"{}\",\"used\":{},\"wire_bytes\":{},\"argc\":{},\"payload_bytes\":{},\"wire_hash_fnv1a64\":\"{:016x}\",\"argument_hash_fnv1a64\":\"{:016x}\",\"alloc_calls\":{},\"alloc_zeroed_calls\":{},\"realloc_calls\":{},\"dealloc_calls\":{},\"alloc_requested_bytes\":{},\"realloc_old_requested_bytes\":{},\"realloc_new_requested_bytes\":{},\"dealloc_requested_bytes\":{},\"live_requested_bytes\":{},\"peak_live_requested_bytes\":{},\"failed_allocations\":{},\"underflow\":{}}}",
        case.label, arm, stage, step, input_bytes, case.legal, value.status, value.used, value.wire_bytes, value.argc, value.payload_bytes, value.wire_hash, value.argument_hash,
        counts.alloc, counts.zeroed, counts.realloc, counts.dealloc, counts.alloc_bytes, counts.realloc_old, counts.realloc_new, counts.dealloc_bytes, counts.live, counts.peak, counts.failed, counts.underflow);
}

fn main() {
    println!("{{\"schema\":\"resp3-projection-byte-ledger-v1\",\"mechanism_only\":true,\"counts_scope\":\"extended decoder Box through normalized alternate release\",\"input_and_print_allocations_excluded\":true,\"rss_or_allocator_usable_bytes\":false,\"realloc_internal_overlap_observable\":false,\"max_command_args\":{}}}", limits::MAX_COMMAND_ARGS);
    let cases = [
        Case { label: "ordinary-get-call-control", argc: 2, shape: Shape::Plain, legal: true },
        Case { label: "attribute-get", argc: 2, shape: Shape::Attribute, legal: true },
        Case { label: "argument-attributes-get", argc: 2, shape: Shape::ArgumentAttributes, legal: true },
        Case { label: "streamed-get", argc: 2, shape: Shape::Streamed, legal: true },
        Case { label: "chunked-get", argc: 2, shape: Shape::Chunked, legal: true },
        Case { label: "mixed-get", argc: 2, shape: Shape::Mixed, legal: true },
        Case { label: "attribute-n65", argc: 65, shape: Shape::Attribute, legal: true },
        Case { label: "streamed-n65", argc: 65, shape: Shape::Streamed, legal: true },
        Case { label: "chunked-n65", argc: 65, shape: Shape::Chunked, legal: true },
        Case { label: "attribute-n513", argc: 513, shape: Shape::Attribute, legal: true },
        Case { label: "streamed-n513", argc: 513, shape: Shape::Streamed, legal: true },
        Case { label: "chunked-n513", argc: 513, shape: Shape::Chunked, legal: true },
        Case { label: "attribute-n4096", argc: 4096, shape: Shape::Attribute, legal: true },
        Case { label: "streamed-n4096", argc: 4096, shape: Shape::Streamed, legal: true },
        Case { label: "chunked-n4096", argc: 4096, shape: Shape::Chunked, legal: true },
        Case { label: "mixed-n4096", argc: 4096, shape: Shape::Mixed, legal: true },
        Case { label: "attribute-n65-key65536", argc: 65, shape: Shape::AttributeLarge(65_536), legal: true },
        Case { label: "attribute-n513-key1048576", argc: 513, shape: Shape::AttributeLarge(1_048_576), legal: true },
        Case { label: "attribute-n4096-key1048576", argc: 4096, shape: Shape::AttributeLarge(1_048_576), legal: true },
        Case { label: "streamed-exact-max-args", argc: limits::MAX_COMMAND_ARGS, shape: Shape::Streamed, legal: true },
        Case { label: "attribute-max-minus-one-args", argc: limits::MAX_COMMAND_ARGS - 1, shape: Shape::Attribute, legal: true },
        Case { label: "attribute-max-args-item-limit", argc: limits::MAX_COMMAND_ARGS, shape: Shape::Attribute, legal: false },
    ];
    for case in cases {
        let input = wire(case);
        for step in [0, if input.len() <= 2048 { 1 } else { 16 * 1024 }] {
            let before = parent(&input, step);
            let after = candidate(&input, step);
            assert_eq!(after.meaning, before.meaning, "{} step {step}", case.label);
            if case.legal {
                assert_eq!(before.meaning.status, "ok", "{}", case.label);
                assert_eq!(before.meaning.used, input.len());
                assert_eq!(before.meaning.argc, case.argc);
            } else { assert_eq!(before.meaning.status, "limit"); }
            for (arm, record) in [("parent", before), ("candidate", after)] {
                assert_eq!(record.released.live, 0);
                for (stage, counts) in [("after-normalize", record.normalized), ("ready-for-command", record.ready), ("released", record.released)] {
                    check_counts(counts);
                    print_counts(case, arm, input.len(), step, stage, record, counts);
                }
            }
        }
    }
}
