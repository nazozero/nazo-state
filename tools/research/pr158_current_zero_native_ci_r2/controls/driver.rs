#[cfg(not(wire_only))]
use nazo_state::{
    ByteStore, DurableStore, FixedClock, WriteStore,
    native::{Native, NativeBackend},
};
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    sync::OnceLock,
    time::{Duration, Instant},
};

/// Nearest-rank upper bounds. Every latency under 2048 ns is exact.
/// For longer intervals, keep eleven significant bits (error < 1/1024).
/// Touch the entire fixed allocation before the RSS and CPU barriers.
struct Latencies {
    bins: Vec<u64>,
    batches: u64,
}
impl Latencies {
    fn new() -> Self {
        let mut bins = vec![u64::MAX; 64 * 1024];
        std::hint::black_box(&bins);
        bins.fill(0);
        Self { bins, batches: 0 }
    }
    fn add(&mut self, ns: u64) {
        let shift = (u64::BITS - ns.leading_zeros()).saturating_sub(11);
        self.bins[shift as usize * 1024 + (ns >> shift) as usize] += 1;
        self.batches += 1;
    }
    fn percentile_us(&self, percent: u64) -> f64 {
        let mut rank = (self.batches * percent).div_ceil(100);
        for (i, count) in self.bins.iter().enumerate() {
            if rank <= *count {
                let shift = (i / 1024).saturating_sub(1);
                let base = (i - shift * 1024) as u64;
                return ((base << shift) | ((1_u64 << shift) - 1)) as f64 / 1000.0;
            }
            rank -= count;
        }
        unreachable!()
    }
}

fn barrier(phase: &str) -> io::Result<()> {
    println!("{{\"phase\":\"{}\"}}", phase);
    io::stdout().flush()?;
    if io::stdin().read_line(&mut String::new())? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}
fn setting(name: &str, default: usize) -> usize {
    std::env::var(name).map_or(default, |s| s.parse().expect("integer setting"))
}
fn key_count() -> usize {
    setting("KEYS", 64)
}
fn pipeline() -> usize {
    setting("PIPELINE", 16)
}
fn x() -> &'static [u8] {
    static X: OnceLock<Vec<u8>> = OnceLock::new();
    X.get_or_init(|| vec![b'x'; setting("VALUE_BYTES", 32)])
}
fn y() -> &'static [u8] {
    static Y: OnceLock<Vec<u8>> = OnceLock::new();
    Y.get_or_init(|| vec![b'y'; setting("VALUE_BYTES", 32)])
}
fn list_key() -> &'static [u8] {
    static K: OnceLock<Vec<u8>> = OnceLock::new();
    K.get_or_init(|| format!("{}benchkey", std::env::var("OWNER").unwrap_or_default()).into_bytes())
}
fn val(i: usize) -> &'static [u8] {
    if i % 7 == 0 || i % 7 == 1 || i % 7 == 3 {
        y()
    } else {
        x()
    }
}
#[derive(Default)]
struct Batch {
    req: Vec<u8>,
    rep: Vec<u8>,
    ops: Vec<Op>,
    // Individual frames and argv are prepared before timing for command/request API controls.
    #[cfg(embedded_commands)]
    frames: Vec<(Vec<Vec<u8>>, std::ops::Range<usize>, std::ops::Range<usize>)>,
}
enum Op {
    Push(bool, Vec<&'static [u8]>, usize),
    Pop(&'static [u8]),
    Del,
    Set(Vec<u8>, &'static [u8]),
    Get(Vec<u8>, &'static [u8]),
    Nx(Vec<u8>, &'static [u8], bool),
    HSet(Vec<u8>, &'static [u8], usize),
    HGet(Vec<u8>, &'static [u8]),
    Range(Vec<&'static [u8]>),
}
fn bulk(out: &mut Vec<u8>, val: &[u8]) {
    write!(out, "${}\r\n", val.len()).unwrap();
    out.extend(val);
    out.extend(b"\r\n");
}
impl Batch {
    fn add(&mut self, op: Op) {
        let mut args: Vec<&[u8]> = vec![];
        #[cfg(embedded_commands)]
        let reply_start = self.rep.len();
        #[cfg(embedded_commands)]
        let request_start = self.req.len();
        let out = &mut self.rep;
        match &op {
            Op::Push(left, chunk, n) => {
                args.extend_from_slice(&[if *left { b"LPUSH" } else { b"RPUSH" }, list_key()]);
                args.extend_from_slice(chunk);
                write!(out, ":{n}\r\n").unwrap();
            }
            Op::Pop(v) => {
                args.extend_from_slice(&[b"RPOP", list_key()]);
                bulk(out, v);
            }
            Op::Del => {
                args.extend_from_slice(&[b"DEL", list_key()]);
                out.extend(b":1\r\n");
            }
            Op::Set(k, v) => {
                args.extend_from_slice(&[b"SET", k, v]);
                out.extend(b"+OK\r\n");
            }
            Op::Get(k, v) => {
                args.extend_from_slice(&[b"GET", k]);
                bulk(out, v);
            }
            Op::Nx(k, v, yes) => {
                args.extend_from_slice(&[b"SET", k, v, b"NX"]);
                out.extend(if *yes { b"+OK\r\n" } else { b"$-1\r\n" });
            }
            Op::HSet(k, v, added) => {
                args.extend_from_slice(&[b"HSET", k, b"f", v]);
                write!(out, ":{added}\r\n").unwrap();
            }
            Op::HGet(k, v) => {
                args.extend_from_slice(&[b"HGET", k, b"f"]);
                bulk(out, v);
            }
            Op::Range(v) => {
                args.extend_from_slice(&[b"LRANGE", list_key(), b"0", b"-1"]);
                write!(out, "*{}\r\n", v.len()).unwrap();
                for value in v {
                    bulk(out, value);
                }
            }
        }
        write!(&mut self.req, "*{}\r\n", args.len()).unwrap();
        #[cfg(embedded_commands)]
        let argv = args.iter().map(|a| a.to_vec()).collect();
        for a in args {
            bulk(&mut self.req, a);
        }
        #[cfg(embedded_commands)]
        self.frames.push((
            argv,
            request_start..self.req.len(),
            reply_start..self.rep.len(),
        ));
        self.ops.push(op);
    }
}
#[cfg(not(wire_only))]
fn embedded<B: NativeBackend>(
    db: Native<B>,
    scenario: &str,
    ms: u64,
    verify: Option<usize>,
) -> io::Result<()> {
    let k = list_key();
    measure(scenario, ms, verify, |b| {
        for op in &b.ops {
            match op {
                Op::Push(left, v, n) => assert_eq!(
                    if *left {
                        db.lpush(k, v)?
                    } else {
                        db.rpush(k, v)?
                    },
                    *n
                ),
                Op::Pop(v) => assert_eq!(db.rpop(k)?.as_deref(), Some(*v)),
                Op::Del => assert!(db.del(k)?),
                Op::Set(k, v) => db.set(k, v)?,
                Op::Get(k, v) => assert_eq!(db.get(k)?.as_deref(), Some(*v)),
                Op::Nx(k, v, expected) => assert_eq!(db.set_nx(k, v)?, *expected),
                Op::HSet(k, v, expected) => assert_eq!(db.hset(k, b"f", v)?, *expected),
                Op::HGet(k, v) => assert_eq!(db.hget(k, b"f")?.as_deref(), Some(*v)),
                Op::Range(v) => assert_eq!(&db.lrange(k, 0, -1)?, v),
            }
        }
        Ok(())
    })
}
fn tcp(port: u16, scenario: &str, ms: u64, verify: Option<usize>) -> io::Result<()> {
    let mut sock = TcpStream::connect(("127.0.0.1", port))?;
    sock.set_nodelay(true)?;
    sock.set_read_timeout(Some(Duration::from_secs(30)))?;
    sock.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut reply = vec![];
    measure(scenario, ms, verify, |b| {
        sock.write_all(&b.req)?;
        reply.resize(b.rep.len(), 0);
        sock.read_exact(&mut reply)?;
        if reply != b.rep {
            let first = reply.iter().zip(&b.rep).position(|(a, b)| a != b).unwrap();
            panic!(
                "unexpected reply at {}: {:?}",
                first,
                String::from_utf8_lossy(&reply[first..reply.len().min(first + 100)])
            );
        }
        Ok(())
    })
}
fn batches(scenario: &str) -> (Vec<Batch>, Vec<Batch>, usize) {
    let mut work = vec![];
    let mut setup = vec![];
    let mut count = 0;
    if scenario == "push" {
        // Exactly 32 LPUSH calls of 32 values each. Start each batch with a reset.
        let mut b = Batch::default();
        b.add(Op::Push(true, vec![val(0)], 1));
        setup.push(b);
        for p in 0..7 {
            let mut b = Batch::default();
            b.add(Op::Del);
            for i in 0..32 {
                b.add(Op::Push(
                    true,
                    (0..32).map(|j| val(p + 32 * i + j)).collect(),
                    32 * (i + 1),
                ));
            }
            count = 32;
            work.push(b);
        }
    } else if scenario.starts_with("queue") {
        let n = if scenario == "queue8" { 8 } else { 8192 };
        for offset in (0..n).step_by(32) {
            let mut b = Batch::default();
            let end = n.min(offset + 32);
            b.add(Op::Push(
                false,
                (offset..end).map(|i| val(6 - i % 7)).collect(),
                end,
            ));
            setup.push(b);
        }
        for phase in 0..7 {
            let mut b = Batch::default();
            for i in 0..32 {
                let pos = phase * 32 + i;
                b.add(Op::Push(true, vec![val(pos)], n + 1));
                b.add(Op::Pop(val(pos + 8197 - n)));
            }
            count = 64;
            work.push(b);
        }
    } else {
        let n = key_count();
        let q = pipeline();
        let stride = stride(scenario);
        assert!(
            q > 0 && n >= q && n.is_multiple_of(q),
            "KEYS must be a multiple of PIPELINE"
        );
        for i in (0..n).step_by(q) {
            let mut b = Batch::default();
            for j in 0..q {
                b.add(if scenario == "hash50" {
                    Op::HSet(key(i + j), x(), 1)
                } else {
                    Op::Set(key(i + j), x())
                });
            }
            setup.push(b);
        }
        let mut state = vec![false; n];
        for batch in 0..(n * stride.max(1) * 2 / q) {
            let mut b = Batch::default();
            for j in 0..q {
                let t = batch * q + j;
                let i = if stride == 0 {
                    t % n
                } else {
                    (t / stride + (t % stride) * (n / 4 + 1)) % n
                };
                let k = key(i);
                if scenario == "nx_fail" {
                    b.add(Op::Nx(k, y(), false));
                } else if stride > 0 && t % stride == 0 {
                    state[i] = !state[i];
                    let value = if state[i] { y() } else { x() };
                    b.add(if scenario == "hash50" {
                        Op::HSet(k, value, 0)
                    } else {
                        Op::Set(k, value)
                    });
                } else {
                    let value = if state[i] { y() } else { x() };
                    b.add(if scenario == "hash50" {
                        Op::HGet(k, value)
                    } else {
                        Op::Get(k, value)
                    });
                }
            }
            count = q;
            work.push(b);
        }
        assert!(!state.into_iter().any(|v| v));
    }
    (setup, work, count)
}
fn stride(scenario: &str) -> usize {
    match scenario {
        "mixed20" => 5,
        "mixed50" | "hash50" => 2,
        "set" => 1,
        "get" | "nx_fail" => 0,
        _ => panic!("unknown workload"),
    }
}
fn key(i: usize) -> Vec<u8> {
    let mut key = format!("{}k{i:07}", std::env::var("OWNER").unwrap_or_default()).into_bytes();
    key.resize(setting("KEY_BYTES", 8).max(key.len()), b'k');
    key
}
// Stream setup for extra resident keys. Never precompute a million request frames.
fn resident(set: bool, run: &mut impl FnMut(&Batch) -> io::Result<()>) -> io::Result<()> {
    let first = key_count();
    let end = setting("RESIDENT_KEYS", first);
    for base in (first..end).step_by(64) {
        let mut b = Batch::default();
        for i in base..end.min(base + 64) {
            b.add(if set {
                Op::Set(key(i), x())
            } else {
                Op::Get(key(i), x())
            });
        }
        run(&b)?;
    }
    Ok(())
}
fn check(
    scenario: &str,
    phase: usize,
    run: &mut impl FnMut(&Batch) -> io::Result<()>,
) -> io::Result<()> {
    let mut b = Batch::default();
    if scenario == "push" {
        b.add(Op::Range(
            (0..1024).rev().map(|i| val((phase + 6) % 7 + i)).collect(),
        ));
    } else if scenario.starts_with("queue") {
        let n = if scenario == "queue8" { 8 } else { 8192 };
        b.add(Op::Range(
            (0..n).map(|i| val(phase * 32 + 8196 - i)).collect(),
        ));
    } else {
        let stride = stride(scenario);
        let sets = if stride == 0 {
            0
        } else {
            (phase * pipeline()).div_ceil(stride)
        };
        for i in 0..key_count() {
            let value = if (sets > i) ^ (sets > i + key_count()) {
                y()
            } else {
                x()
            };
            b.add(if scenario == "hash50" {
                Op::HGet(key(i), value)
            } else {
                Op::Get(key(i), value)
            });
        }
    }
    run(&b)
}
fn measure(
    scenario: &str,
    ms: u64,
    verify: Option<usize>,
    mut run: impl FnMut(&Batch) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(phase) = verify {
        check(scenario, phase, &mut run)?;
        resident(false, &mut run)?;
        println!("{{\"reopen_verified\":true}}");
        return Ok(());
    }
    resident(true, &mut run)?;
    let (setup, work, n) = batches(scenario);
    for batch in &setup {
        run(batch)?;
    }
    let mut phase = 0;
    for _ in 0..4 {
        run(&work[phase])?;
        phase = (phase + 1) % work.len();
    }
    check(scenario, phase, &mut run)?;
    let mut samples = Latencies::new();
    let d = Duration::from_millis(ms);
    barrier("ready")?;
    let cap = setting("BATCH_LIMIT", usize::MAX) as u64;
    let minimum = setting("MIN_BATCHES", 1000) as u64;
    let hard_limit = Duration::from_millis(setting("MAX_MS", 15000) as u64);
    let byte_cap = setting("REQUEST_BYTE_LIMIT", usize::MAX) as u64;
    let request_bytes = work[0].req.len() as u64;
    let mut request_total = 0_u64;
    let start = Instant::now();
    while (start.elapsed() < d || samples.batches < minimum)
        && start.elapsed() < hard_limit
        && samples.batches < cap
        && request_total.saturating_add(request_bytes) <= byte_cap
    {
        let at = Instant::now();
        run(&work[phase])?;
        samples.add(at.elapsed().as_nanos() as u64);
        request_total += work[phase].req.len() as u64;
        phase = (phase + 1) % work.len();
    }
    let seconds = start.elapsed().as_secs_f64();
    barrier("measured")?;
    check(scenario, phase, &mut run)?;
    resident(false, &mut run)?;
    let commands = samples.batches * n as u64;
    if let Ok(path) = std::env::var("HISTOGRAM") {
        let mut hist = Vec::new();
        for (bin, count) in samples.bins.iter().enumerate() {
            if *count == 0 {
                continue;
            }
            let shift = (bin / 1024).saturating_sub(1);
            let base = (bin - shift * 1024) as u64;
            let ns = (base << shift) | ((1_u64 << shift) - 1);
            writeln!(&mut hist, "{ns} {count}")?;
        }
        std::fs::write(path, hist)?;
    }
    println!(
        "{{\"seconds\":{},\"batches\":{},\"commands\":{},\"phase\":{},\"p50_us\":{},\"p99_us\":{},\"commands_per_second\":{},\"debug_assertions\":{},\"request_bytes\":{},\"minimum_batches_met\":{},\"final_state_verified\":true}}",
        seconds,
        samples.batches,
        commands,
        phase,
        samples.percentile_us(50),
        samples.percentile_us(99),
        commands as f64 / seconds,
        cfg!(debug_assertions),
        request_total,
        samples.batches >= minimum
    );
    Ok(())
}
#[cfg(embedded_commands)]
fn command_api(
    runtime: nazo_state_server::EmbeddedCommands<'_>,
    request: bool,
    scenario: &str,
    ms: u64,
    verify: Option<usize>,
) -> io::Result<()> {
    let mut connection = runtime.connect(nazo_state_server::resp_codec::RespVersion::Resp2);
    measure(scenario, ms, verify, |batch| {
        for (argv, frame, expected) in &batch.frames {
            let reply = if request {
                connection.request(&batch.req[frame.clone()])?
            } else {
                let mut refs: [&[u8]; 64] = [&[]; 64];
                assert!(argv.len() <= refs.len());
                for (to, arg) in refs.iter_mut().zip(argv) {
                    *to = arg;
                }
                connection.command(&refs[..argv.len()])?
            };
            assert_eq!(reply, batch.rep[expected.clone()]);
        }
        Ok(())
    })
}
fn main() -> io::Result<()> {
    let a: Vec<_> = std::env::args().collect();
    #[cfg(not(wire_only))]
    let shards = nazo_state::default_shard_count();
    #[cfg(not(wire_only))]
    if a[1] == "shards" {
        println!("{shards}");
        return Ok(());
    }
    let s = &a[3];
    let ms = a[4].parse().unwrap();
    let q = a.get(5).map(|n| n.parse().unwrap());
    #[cfg(embedded_commands)]
    {
        use nazo_state_server::EmbeddedCommands;
        let request = std::env::var("COMMAND_API").is_ok_and(|v| v == "request");
        match a[1].as_str() {
            "memory" => {
                return command_api(
                    EmbeddedCommands::memory(&ByteStore::new(shards)),
                    request,
                    s,
                    ms,
                    q,
                );
            }
            "write" => {
                return command_api(
                    EmbeddedCommands::write(&WriteStore::open_with_shards_and_clock(
                        &a[2],
                        shards,
                        FixedClock::new(),
                    )?),
                    request,
                    s,
                    ms,
                    q,
                );
            }
            "sync" => {
                return command_api(
                    EmbeddedCommands::sync(&DurableStore::open_with_shards_and_clock(
                        &a[2],
                        shards,
                        FixedClock::new(),
                    )?),
                    request,
                    s,
                    ms,
                    q,
                );
            }
            _ => {}
        }
    }
    match a[1].as_str() {
        "tcp" => tcp(a[2].parse().unwrap(), s, ms, q),
        #[cfg(not(wire_only))]
        "memory" => memory_controlled(shards, s, ms, q),
        #[cfg(not(wire_only))]
        "write" => embedded(
            Native::new(WriteStore::open_with_shards_and_clock(
                &a[2],
                shards,
                FixedClock::new(),
            )?),
            s,
            ms,
            q,
        ),
        #[cfg(not(wire_only))]
        "sync" => embedded(
            Native::new(DurableStore::open_with_shards_and_clock(
                &a[2],
                shards,
                FixedClock::new(),
            )?),
            s,
            ms,
            q,
        ),
        _ => panic!("unsupported surface"),
    }
}

// Research harness only. Setup and capability verification are outside timing.
#[cfg(not(wire_only))]
fn memory_controlled(shards: usize, scenario: &str, ms: u64, verify: Option<usize>) -> io::Result<()> {
    use nazo_state::{AccessConfig, AccessMode, KeyObserver};
    use nazo_state::native::search::{DocumentKind, Field, FieldKind, Schema, SearchIndex, order};
    use std::collections::BTreeSet;
    use std::sync::{Arc, atomic::{AtomicU64, Ordering}};

    assert!(verify.is_none(), "this capability panel uses Memory only");
    let context = std::env::var("CAPABILITY_CONTEXT").unwrap_or_else(|_| "none".into());
    let store = ByteStore::new(shards);
    let access = match context.as_str() {
        "lru" => AccessMode::Lru,
        "lfu" => AccessMode::Lfu,
        "lrm" => AccessMode::Lrm,
        "none" | "observer" | "watch_other" | "search_match" | "search_other" | "search_other_query" => AccessMode::Disabled,
        _ => panic!("unknown capability context"),
    };
    if access != AccessMode::Disabled {
        store.configure_access(AccessConfig {
            mode: access, lfu_log_factor: 0, lfu_decay_minutes: 0,
        })?;
    }
    let observer = if context == "observer" {
        let counter = Arc::new(AtomicU64::new(0));
        let counted = counter.clone();
        let observer: Arc<KeyObserver> = Arc::new(move |_, _| {
            counted.fetch_add(1, Ordering::Relaxed);
        });
        store.observe_keys(&observer);
        Some((observer, counter))
    } else { None };
    // Persistent, unrelated WATCH tokens. Workload setup must not retire them.
    // This exercises real live registries, not re-registration inside timing;
    // randomized routing does not promise every shard has a registered token.
    let watched_keys: Vec<Vec<u8>> = if context == "watch_other" {
        (0..key_count()).map(|n| format!("watch-other:{n}").into_bytes()).collect()
    } else { Vec::new() };
    let watched_refs: Vec<&[u8]> = watched_keys.iter().map(Vec::as_slice).collect();
    let watches = store.watch_keys(&watched_refs)?;
    let mut index = if context.starts_with("search_") {
        let schema = Schema {
            options: Default::default(), identity: b"control-index".to_vec(), incarnation: 0,
            language: "english".into(), stopwords: Vec::new(), models: Default::default(),
            synonyms: Vec::new(), source: DocumentKind::Hash,
            prefixes: vec![if context == "search_match" { Vec::new() } else { b"other:".to_vec() }],
            fields: vec![Field { source: b"f".to_vec(), name: b"f".to_vec(),
                kind: FieldKind::Text, options: Default::default() }],
        };
        let image = serde_json::to_vec(&(vec![(b"control-index".to_vec(), schema.clone())],
            Vec::<(Vec<u8>, Vec<u8>)>::new(), Vec::<(Vec<u8>, Vec<Vec<u8>>)>::new()))
            .map_err(io::Error::other)?;
        store.native_search_scope(|read| Ok((order::catalog_changes(read, Some(&image), Default::default())?, ())))?;
        let mut index = SearchIndex::new(schema)?;
        if context == "search_other_query" {
            // A real prior query activates index generation tracking even when
            // its source prefix does not include this workload's keys.
            index.refresh(|previous, visit| store.index_snapshot(previous, visit))?;
            assert!(index.query(b"*", None)?.is_empty());
        }
        Some(index)
    } else { None };

    // Keep the original checked batch generator and measurement loop intact.
    // Both source roles use the same borrowed backend monomorphization here.
    embedded(Native::new(&store), scenario, ms, verify)?;

    for (key, token) in watched_keys.iter().zip(&watches) {
        assert!(store.update(key, |_| (nazo_state::Change::Keep,
            token.unchanged_at(std::time::Instant::now())))?,
            "unrelated live WATCH token was invalidated");
    }
    let publications = observer.as_ref().map(|(_, count)| count.load(Ordering::Relaxed));
    if let Some(count) = publications { assert!(count > 0); }
    assert_eq!(store.access_config().mode, access);
    let mut index_counts = Vec::new();
    if let Some(index) = &mut index {
        index.refresh(|previous, visit| store.index_snapshot(previous, visit))?;
        for token in [x(), y()] {
            let actual: BTreeSet<_> = index.query(token, None)?.into_iter().map(|row| row.identity.to_vec()).collect();
            let mut expected = BTreeSet::new();
            if context == "search_match" && scenario == "hash50" {
                let native = Native::new(&store);
                for number in 0..key_count() {
                    let key = key(number);
                    if native.hget(&key, b"f")?.as_deref() == Some(token) { expected.insert(key); }
                }
            }
            assert_eq!(actual, expected, "final indexed projections differ from source bytes");
            index_counts.push(actual.len());
        }
    }
    println!("{}", serde_json::json!({
        "capability_context": context, "capability_verified": true,
        "live_unrelated_watch_count": watches.len(),
        "publication_count_including_setup_and_checks": publications,
        "final_index_token_counts": index_counts, "access_mode": format!("{access:?}"),
    }));
    Ok(())
}
