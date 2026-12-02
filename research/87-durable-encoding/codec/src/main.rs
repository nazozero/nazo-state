mod compress;
mod files;
mod format;
use compress::Context;
use format::{Op, Plain, Row};
use std::hint::black_box;
use std::io::Write;
use std::time::{Duration, Instant, UNIX_EPOCH};

#[cfg(feature = "alloc-count")]
mod alloc {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub static CALLS: AtomicU64 = AtomicU64::new(0);
    pub static BYTES: AtomicU64 = AtomicU64::new(0);
    struct Meter;
    #[global_allocator]
    static METER: Meter = Meter;
    unsafe impl GlobalAlloc for Meter {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            CALLS.fetch_add(1, Relaxed);
            BYTES.fetch_add(l.size() as u64, Relaxed);
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { System.dealloc(p, l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            CALLS.fetch_add(1, Relaxed);
            BYTES.fetch_add(n as u64, Relaxed);
            unsafe { System.realloc(p, l, n) }
        }
    }
    pub fn now() -> (u64, u64) {
        (CALLS.load(Relaxed), BYTES.load(Relaxed))
    }
}
#[cfg(not(feature = "alloc-count"))]
mod alloc {
    pub fn now() -> (u64, u64) {
        (0, 0)
    }
}

#[repr(C)]
struct Timespec {
    sec: i64,
    nanos: i64,
}
unsafe extern "C" {
    fn clock_gettime(id: i32, ts: *mut Timespec) -> i32;
}
fn cpu() -> u64 {
    let mut t = Timespec { sec: 0, nanos: 0 };
    assert_eq!(unsafe { clock_gettime(3, &mut t) }, 0);
    t.sec as u64 * 1_000_000_000 + t.nanos as u64
}
struct Case {
    name: &'static str,
    native: Vec<Plain>,
    bulk: Vec<Row>,
}
fn case(name: &'static str, native: Vec<Plain>) -> Case {
    let bulk = native
        .iter()
        .map(|r| {
            let wire = postcard::to_stdvec(r).unwrap();
            let (b, rem): (Row, _) = postcard::take_from_bytes(&wire).unwrap();
            assert!(rem.is_empty());
            assert_eq!(postcard::to_stdvec(&b).unwrap(), wire);
            b
        })
        .collect();
    Case { name, native, bulk }
}
const CASES: &[&str] = &[
    "random32",
    "random64",
    "random4096",
    "random65536",
    "repeat32",
    "repeat4096",
    "repeat65536",
    "structured_bytes",
    "ttl_renew4096",
    "mix_shared_keys",
    "mix_random_keys",
    "hotcold",
    "integer_native",
];
fn build(name: &'static str, data: &[u8]) -> Case {
    let mut offset = 0usize;
    let mut random = |n| {
        let start = offset;
        offset += n;
        data[start..offset].to_vec()
    };
    let mut key_offset = 8 * 1024 * 1024;
    let mut rows = vec![];
    for i in 0..96 {
        let count = if name.starts_with("mix_") { 12 } else { 1 };
        let mut row = Vec::new();
        for j in 0..count {
            let k = if name == "mix_shared_keys" {
                format!("tenant/0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ/item/{i:03}/{j:02}")
                    .into_bytes()
            } else if name == "mix_random_keys" {
                let start = key_offset;
                key_offset += 55;
                data[start..key_offset].to_vec()
            } else if name == "hotcold" && i % 8 == 0 {
                format!("cold{i:02}").into_bytes()
            } else {
                b"hot-key-001".to_vec()
            };
            if count > 1 && j % 3 == 2 {
                row.push(Op::Delete { key: k });
                continue;
            }
            let v = match name {
                "random32" | "mix_shared_keys" | "mix_random_keys" => random(32),
                "random64" => random(64),
                "random4096" => random(4096),
                "random65536" => random(65536),
                "repeat32" => vec![i as u8; 32],
                "repeat4096" => vec![i as u8; 4096],
                "repeat65536" => vec![i as u8; 65536],
                "ttl_renew4096" => data[..4096].to_vec(), // repeated high-entropy value, changing expiry
                "hotcold" => random(if i % 8 == 0 { 65536 } else { 32 }),
                "structured_bytes" => postcard::to_stdvec(&(
                    i as u64,
                    "open",
                    [3u16, 5, 7, 1234],
                    "status/authorized",
                    i % 2 == 0,
                ))
                .unwrap(),
                _ => unreachable!(),
            };
            let expires_at = if name == "ttl_renew4096" || (count > 1 && j % 3 == 1) {
                Some(UNIX_EPOCH + Duration::new(1_800_000_000 + i as u64, (i * 473 + 10000) as u32))
            } else {
                None
            };
            row.push(Op::Put {
                key: k,
                value: v,
                expires_at,
            });
        }
        rows.push(row);
    }
    case(name, rows)
}
#[derive(Debug, Copy, Clone, PartialEq)]
enum Method {
    Generic,
    Bulk,
    BulkReserved,
    Literal,
    Front,
    Lz4,
    Zstd,
}
const METHODS: [Method; 7] = [
    Method::Generic,
    Method::Bulk,
    Method::BulkReserved,
    Method::Literal,
    Method::Front,
    Method::Lz4,
    Method::Zstd,
];
struct Frame {
    header: [u8; 20],
    payload: Vec<u8>,
}
fn frame(payload: Vec<u8>) -> Frame {
    let mut header = [0; 20];
    let n = payload.len() as u64;
    header[..8].copy_from_slice(&n.to_le_bytes());
    header[8..16].copy_from_slice(&(!n).to_le_bytes());
    header[16..].copy_from_slice(&crc32fast::hash(&payload).to_le_bytes());
    Frame { header, payload }
}
fn verify(f: &Frame) -> Result<&[u8], &'static str> {
    let n = u64::from_le_bytes(f.header[..8].try_into().unwrap());
    let inv = u64::from_le_bytes(f.header[8..16].try_into().unwrap());
    if n != !inv || n != f.payload.len() as u64 {
        return Err("length");
    }
    if crc32fast::hash(&f.payload) != u32::from_le_bytes(f.header[16..].try_into().unwrap()) {
        return Err("crc");
    }
    Ok(&f.payload)
}
fn bulk_reserved(row: &Row) -> Vec<u8> {
    let dest = Vec::with_capacity(format::first_capacity(row));
    postcard::to_extend(row, dest).unwrap()
}
fn encode(m: Method, c: &Case, i: usize, ctx: &mut Context) -> Frame {
    frame(match m {
        Method::Generic => postcard::to_stdvec(&c.native[i]).unwrap(),
        Method::Bulk => postcard::to_stdvec(&c.bulk[i]).unwrap(),
        Method::BulkReserved => bulk_reserved(&c.bulk[i]),
        Method::Literal => format::compact::<false>(&c.bulk[i]).unwrap(),
        Method::Front => format::compact::<true>(&c.bulk[i]).unwrap(),
        Method::Lz4 | Method::Zstd => ctx.pack(bulk_reserved(&c.bulk[i]), m == Method::Zstd),
    })
}
fn parse<T: serde::de::DeserializeOwned>(input: &[u8]) -> Result<T, &'static str> {
    let (ops, extra) = postcard::take_from_bytes(input).map_err(|_| "postcard")?;
    if extra.is_empty() {
        Ok(ops)
    } else {
        Err("extra input")
    }
}
fn decode(m: Method, f: &Frame, ctx: &mut Context, check: Option<(&Plain, &Row)>) {
    let physical = verify(f).unwrap();
    if m == Method::Generic {
        let decoded: Plain = parse(physical).unwrap();
        if let Some((plain, _)) = check {
            assert_eq!(&decoded, plain);
        }
        black_box(decoded);
        return;
    }
    let row: Row = match m {
        Method::Bulk | Method::BulkReserved => parse(physical).unwrap(),
        Method::Lz4 | Method::Zstd => {
            parse(&ctx.unpack(physical, m == Method::Zstd).unwrap()).unwrap()
        }
        Method::Literal | Method::Front => format::expand(physical).unwrap(),
        Method::Generic => unreachable!(),
    };
    if let Some((_, expected)) = check {
        assert_eq!(&row, expected);
    }
    black_box(row);
}
fn measure(mut f: impl FnMut(usize), count: usize, loops: usize) -> (f64, f64, f64, f64) {
    let w = Instant::now();
    let t = cpu();
    let (a, b) = alloc::now();
    for _ in 0..loops {
        for i in 0..count {
            f(i);
        }
    }
    let (a2, b2) = alloc::now();
    let used = cpu() - t;
    let wall = w.elapsed().as_nanos();
    let n = (count * loops) as f64;
    (
        used as f64 / n,
        wall as f64 / n,
        (a2 - a) as f64 / n,
        (b2 - b) as f64 / n,
    )
}
fn main() {
    let arguments: Vec<_> = std::env::args().collect();
    match arguments.get(1).map(String::as_str) {
        Some("write-files") => return files::write_run(&arguments),
        Some("read-file") => return files::read_run(&arguments),
        _ => {}
    }
    let fixture = std::fs::read(std::env::args().nth(1).expect("path from make-input.py")).unwrap();
    let rep: usize = std::env::args()
        .nth(2)
        .as_deref()
        .unwrap_or("0")
        .parse()
        .unwrap();
    eprintln!(
        "LZ4/Zstd numeric versions {:?}; Rust alloc count {}; rep {rep}",
        compress::versions(),
        cfg!(feature = "alloc-count")
    );
    let now = cpu();
    let mut ctx = Context::new();
    eprintln!(
        "Zstd C/D context creation {} thread CPU ns; first use timed in cold column",
        cpu() - now
    );
    println!(
        "rep\tcase\tmethod\tframes\tB_per_frame\tenc_cpu_ns\tdec_cpu_ns\tenc_wall_ns\tdec_wall_ns\tenc_alloc_calls\tdec_alloc_calls\tenc_requested_B\tdec_requested_B\tcold_first_enc_ns\tcold_first_dec_ns\tcompressed_frames"
    );
    for &name in CASES {
        if name == "integer_native" {
            continue;
        }
        let c = build(name, &fixture);
        let n = c.native.len();
        let mut cases = METHODS;
        cases.rotate_left(rep % METHODS.len());
        for m in cases {
            // Fresh compressor context for each workload/method; first library use separately timed.
            if m == Method::Zstd {
                ctx = Context::new();
            }
            let t = cpu();
            let first = encode(m, &c, 0, &mut ctx);
            let coldenc = cpu() - t;
            let t = cpu();
            decode(m, &first, &mut ctx, None);
            let colddec = cpu() - t;
            let frames: Vec<_> = (0..n).map(|i| encode(m, &c, i, &mut ctx)).collect();
            let total = frames.iter().map(|f| 20 + f.payload.len()).sum::<usize>();
            for (i, f) in frames.iter().enumerate() {
                decode(m, f, &mut ctx, Some((&c.native[i], &c.bulk[i])));
            }
            let raw_total = c
                .native
                .iter()
                .map(|r| postcard::to_stdvec(r).unwrap().len() + 20)
                .sum::<usize>();
            let loops = if cfg!(feature = "alloc-count") {
                1
            } else {
                (4_000_000 / raw_total).clamp(3, 48)
            };
            let (et, ew, ea, eb) = measure(
                |i| {
                    black_box(encode(m, black_box(&c), i, &mut ctx));
                },
                n,
                loops,
            );
            let (dt, dw, da, db) = measure(
                |i| decode(m, black_box(&frames[i]), &mut ctx, None),
                n,
                loops,
            );
            let compressed = if m == Method::Lz4 || m == Method::Zstd {
                frames
                    .iter()
                    .filter(|f| f.payload.last() == Some(&1))
                    .count()
            } else {
                0
            };
            println!(
                "{rep}\t{}\t{m:?}\t{n}\t{:.2}\t{et:.2}\t{dt:.2}\t{ew:.2}\t{dw:.2}\t{ea:.2}\t{da:.2}\t{eb:.2}\t{db:.2}\t{coldenc}\t{colddec}\t{compressed}",
                c.name,
                total as f64 / n as f64
            );
            std::io::stdout().flush().unwrap();
        }
    }
    // True integer and nested native schemas: same generic production shape and native rehydration.
    // Byte-only candidates are inapplicable. Preserve this domain explicitly.
    native_controls(rep);
}
#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct NativeRecord {
    id: u64,
    label: String,
    counters: [u16; 4],
    active: bool,
}
fn native_controls(rep: usize) {
    fn run<B: serde::Serialize + serde::de::DeserializeOwned + std::fmt::Debug + PartialEq>(
        rep: usize,
        name: &str,
        rows: &[Vec<Op<B>>],
    ) {
        let fs: Vec<_> = rows
            .iter()
            .map(|r| frame(postcard::to_stdvec(r).unwrap()))
            .collect();
        for (f, r) in fs.iter().zip(rows) {
            assert_eq!(&parse::<Vec<Op<B>>>(verify(f).unwrap()).unwrap(), r);
        }
        let n = fs.len();
        let loops = if cfg!(feature = "alloc-count") {
            1
        } else {
            1000
        };
        let (et, ew, ea, eb) = measure(
            |i| {
                black_box(frame(postcard::to_stdvec(black_box(&rows[i])).unwrap()));
            },
            n,
            loops,
        );
        let (dt, dw, da, db) = measure(
            |i| {
                black_box(parse::<Vec<Op<B>>>(verify(black_box(&fs[i])).unwrap()).unwrap());
            },
            n,
            loops,
        );
        let size = fs.iter().map(|f| 20 + f.payload.len()).sum::<usize>() as f64 / n as f64;
        println!(
            "{rep}\t{name}\tGeneric\t{n}\t{size:.2}\t{et:.2}\t{dt:.2}\t{ew:.2}\t{dw:.2}\t{ea:.2}\t{da:.2}\t{eb:.2}\t{db:.2}\tNA\tNA\t0"
        );
    }
    let ints = (0..96)
        .map(|i| {
            vec![Op::Put {
                key: i,
                value: i * 491_573u64,
                expires_at: None,
            }]
        })
        .collect::<Vec<_>>();
    run(rep, "integer_native", &ints);
    let records = (0..96)
        .map(|i| {
            let v = |id| NativeRecord {
                id,
                label: format!("stable/{id}"),
                counters: [1, 7, 19, 6144],
                active: true,
            };
            vec![Op::Put {
                key: v(i),
                value: v(i + 1),
                expires_at: None,
            }]
        })
        .collect::<Vec<_>>();
    run(rep, "structure_native", &records);
}
