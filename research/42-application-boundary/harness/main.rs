mod adapter;
#[allow(dead_code)]
#[path = "../closed/resources.rs"]
mod resources;
mod wire;
use adapter::{Api, Res, Shared, fill, key, stamp};
use hdrhistogram::Histogram;
use serde_json::json;
use std::sync::{Barrier, mpsc};
use std::time::{Duration, Instant};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
}
fn pin(core: usize) {
    unsafe {
        let mut m = std::mem::zeroed();
        libc::CPU_SET(core, &mut m);
        assert_eq!(libc::sched_setaffinity(0, std::mem::size_of_val(&m), &m), 0);
    }
}
fn cpu(clock: libc::clockid_t) -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(unsafe { libc::clock_gettime(clock, &mut t) }, 0);
    (t.tv_sec as u64) * 1_000_000_000 + t.tv_nsec as u64
}
fn hist() -> Histogram<u64> {
    Histogram::new_with_bounds(1, 60_000_000_000, 3).unwrap()
}
fn quantiles(h: &Histogram<u64>) -> serde_json::Value {
    let p = |q| {
        if h.is_empty() {
            None
        } else {
            Some(h.value_at_quantile(q))
        }
    };
    let bins: Vec<_> = h
        .iter_recorded()
        .map(|v| {
            [
                h.highest_equivalent(v.value_iterated_to()),
                v.count_at_value(),
            ]
        })
        .collect();
    json!({"samples":h.len(),"p95":p(0.95),"p99":p(0.99),
           "p999":if h.len()>=100000{p(0.999)}else{None},"bins":bins})
}
struct C<'a> {
    engine: &'a str,
    work: &'a str,
    threads: usize,
    keys: usize,
    size: usize,
    per: usize,
    sample: usize,
    path: &'a str,
    history: &'a str,
    dual: bool,
    shadow_first: bool,
    dist: &'a str,
    seed: u64,
    pins: Vec<usize>,
    shards: usize,
    addr: &'a str,
    server: Option<u32>,
}
impl C<'_> {
    fn finite(&self) -> bool {
        matches!(
            self.work,
            "insert" | "growth" | "delete" | "getdel" | "nx_miss" | "persist"
        )
    }
    fn empty(&self) -> bool {
        matches!(self.work, "insert" | "growth" | "nx_miss")
    }
    fn integer(&self) -> bool {
        matches!(self.work, "incr" | "native_atomic")
    }
    fn batch(&self) -> bool {
        matches!(self.work, "mget4" | "batch4" | "atomic4" | "pipe_get4")
    }
    fn initial_ttl(&self) -> bool {
        matches!(self.work, "ttl" | "renew" | "persist")
    }
    fn owned_keys(&self) -> bool {
        self.finite() || matches!(self.work, "rmw" | "replace")
    }
    fn modifies_bytes(&self, r: bool) -> bool {
        matches!(
            self.work,
            "insert" | "growth" | "replace" | "rmw" | "nx_miss" | "ttlset" | "batch4" | "atomic4"
        ) || r && matches!(self.work, "mix20" | "mix50")
    }
    fn deletions(&self) -> bool {
        matches!(self.work, "delete" | "getdel")
    }
}
struct W {
    id: usize,
    start_lag: u64,
    warm_cpu: u64,
    warm_wall: u64,
    minflt: i64,
    vcsw: i64,
    ivcsw: i64,
    delta: Vec<u32>,
    h: Histogram<u64>,
    request: Histogram<u64>,
    wall: u64,
    cpu: u64,
    checked: u64,
}
fn usage() -> libc::rusage {
    let mut u = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_THREAD, &mut u) }, 0);
    u
}
fn run<'a>(
    c: &C<'_>,
    i: usize,
    mut a: Api<'a>,
    mut shadow: Option<Api<'a>>,
    warm_gate: &Barrier,
    start: &std::sync::OnceLock<Instant>,
    ready: &Barrier,
    go: &Barrier,
    cdf: &[f64],
) -> Res<W> {
    pin(c.pins[i]);
    let mut rng = Rng(c.seed ^ ((i as u64 + 1).wrapping_mul(0xf109e8acd84b780a)));
    let mut sam = Rng(c.seed ^ i as u64 ^ 0x611a1ef);
    let mut samples = hist();
    let mut request = hist();
    let mut delta = vec![0u32; c.keys];
    let mut values = std::array::from_fn(|_| fill(c.size));
    let mut offset = 0usize;
    let mut checked = 0u64;
    // Both dual-table arms have identical construction, verification and barriers.
    // Replay only reads, consuming the mixed write RNG draw without changing any value.
    warm_gate.wait();
    let warm_start = Instant::now();
    let cpu0 = cpu(libc::CLOCK_THREAD_CPUTIME_ID);
    if c.history != "none" {
        let table = if c.history == "target" {
            &mut a
        } else {
            shadow.as_mut().unwrap()
        };
        let mut prefix = Rng(rng.0);
        for _ in 0..32768 {
            let idx = prefix.next() as usize % c.keys;
            if c.work == "mix20" {
                prefix.next();
            }
            table.single(key(idx), &values[0], false)?;
        }
    }
    let warm_cpu = cpu(libc::CLOCK_THREAD_CPUTIME_ID) - cpu0;
    let warm_wall = warm_start.elapsed().as_nanos() as u64;
    ready.wait();
    go.wait();
    let began = *start.get().unwrap();
    let start_lag = began.elapsed().as_nanos() as u64;
    let usage0 = usage();
    let tc = cpu(libc::CLOCK_THREAD_CPUTIME_ID);
    for j in 0..c.per {
        if c.sample != 0 && j % c.sample == 0 {
            offset = (sam.next() as usize) % c.sample;
        }
        let want = c.sample != 0 && j % c.sample == offset;
        let t0 = want.then(Instant::now);
        let span = if c.owned_keys() {
            c.keys / c.threads
        } else {
            c.keys
        };
        let r = rng.next();
        let rank = if c.finite() {
            j
        } else {
            match c.dist {
                "uniform" => (r as usize) % span,
                "hot" => {
                    if (r >> 32) % 100 < 95 {
                        r as usize % 16.min(span)
                    } else {
                        r as usize % span
                    }
                }
                "zipf" => cdf
                    .partition_point(|x| *x < (r >> 11) as f64 / ((1u64 << 53) as f64))
                    .min(span - 1),
                _ => unreachable!(),
            }
        };
        let idx = rank + if c.owned_keys() { i * span } else { 0 };
        let idx = if c.batch() { idx & !3 } else { idx };
        let width = if c.batch() { 4 } else { 1 };
        let mut ks = [[0; 16]; 4];
        for w in 0..width {
            ks[w] = key(idx + w + if c.work == "miss" { c.keys } else { 0 });
        }
        let write = match c.work {
            "mix20" => rng.next().is_multiple_of(5),
            "mix50" => rng.next() & 1 != 0,
            _ => false,
        };
        if c.modifies_bytes(write) || c.work == "nx_hit" {
            for w in 0..width {
                let version = if matches!(c.work, "replace" | "rmw") {
                    ((delta[idx + w] + 1) & 1) as u8
                } else {
                    1
                };
                stamp(&mut values[w], &ks[w], version);
            }
        }
        let entered = want.then(Instant::now);
        let reply = if c.engine == "generator" {
            std::hint::black_box((&ks, &values, write));
            1
        } else {
            if c.path == "single" {
                a.single(ks[0], &values[0], write)?
            } else {
                a.apply(
                    if c.work == "growth" { "insert" } else { c.work },
                    ks,
                    &values,
                    write,
                )?
            }
        };
        if let Some(entered) = entered {
            let e = Instant::now();
            samples.record((e - entered).as_nanos().max(1) as u64)?;
            request.record((e - t0.unwrap()).as_nanos().max(1) as u64)?;
        }
        checked = checked.wrapping_add(reply);
        if c.integer()
            || c.modifies_bytes(write)
            || c.deletions()
            || matches!(c.work, "persist" | "renew")
        {
            for w in 0..width {
                delta[idx + w] += 1;
            }
        }
    }
    let wall = began.elapsed().as_nanos() as u64;
    let cpu = cpu(libc::CLOCK_THREAD_CPUTIME_ID) - tc;
    let usage1 = usage();
    Ok(W {
        id: i,
        start_lag,
        warm_cpu,
        warm_wall,
        minflt: usage1.ru_minflt - usage0.ru_minflt,
        vcsw: usage1.ru_nvcsw - usage0.ru_nvcsw,
        ivcsw: usage1.ru_nivcsw - usage0.ru_nivcsw,
        delta,
        h: samples,
        request,
        wall,
        cpu,
        checked,
    })
}
fn combined(a: resources::Usage, b: Option<resources::Usage>) -> resources::Usage {
    if let Some(b) = b {
        resources::Usage {
            rss_kib: a.rss_kib.zip(b.rss_kib).map(|(a, b)| a + b),
            pss_kib: a.pss_kib.zip(b.pss_kib).map(|(a, b)| a + b),
            ..a
        }
    } else {
        a
    }
}
fn case(args: &[String], path: &str, history: &str, dual: bool, shadow_first: bool) -> Res<()> {
    let case_start = Instant::now();
    let case_cpu = cpu(libc::CLOCK_PROCESS_CPUTIME_ID);
    if args.len() != 14 {
        return Err("usage: iface ENGINE WORK THREADS KEYS BYTES PER_THREAD SAMPLE_EVERY DIST SEED CPU_LIST SHARDS ADDR PID (0 for embedded)".into());
    }
    let c = C {
        path,
        history,
        dual,
        shadow_first,
        engine: &args[1],
        work: &args[2],
        threads: args[3].parse()?,
        keys: args[4].parse()?,
        size: args[5].parse()?,
        per: args[6].parse()?,
        sample: args[7].parse()?,
        dist: &args[8],
        seed: args[9].parse()?,
        pins: args[10]
            .split(',')
            .map(str::parse)
            .collect::<Result<_, _>>()?,
        shards: args[11].parse()?,
        addr: &args[12],
        server: Some(args[13].parse()?).filter(|n| *n > 0),
    };
    assert!(
        c.size >= 24
            && c.keys >= 16
            && c.threads == c.pins.len()
            && c.keys % c.threads == 0
            && c.keys % 4 == 0
    );
    assert!(!c.finite() || c.per <= c.keys / c.threads);
    let ticks = resources::ticks_per_second()?;
    let open_start = Instant::now();
    assert!(matches!(c.engine, "kevy" | "nazo") && matches!(c.work, "read" | "mix20"));
    assert_eq!(c.dist, "uniform");
    assert!(
        matches!(c.path, "single" | "generic") && matches!(c.history, "target" | "other" | "none")
    );
    assert!(c.history == "none" || c.dual);
    let make = || Shared::open(c.engine, c.work, c.shards, c.addr);
    let first = make()?;
    let second = if c.dual { Some(make()?) } else { None };
    let (s, shadow) = if c.dual && c.shadow_first {
        (second.unwrap(), Some(first))
    } else {
        (first, second)
    };
    let open_ns = open_start.elapsed().as_nanos() as u64;
    let pre = Instant::now();
    let mut audit = s.connect()?;
    let mut input = fill(c.size);
    let fill_count = if c.empty() && c.work != "growth" {
        0
    } else {
        c.keys
    };
    let seed_shadow = || -> Res<()> {
        if let Some(shadow) = &shadow {
            let mut a = shadow.connect()?;
            let mut value = fill(c.size);
            for i in 0..fill_count {
                let k = key(i);
                stamp(&mut value, &k, 0);
                a.seed(k, &value, false, false)?;
            }
            for i in 0..fill_count.min(8192) {
                assert!(a.get(&key(i))?.is_some());
            }
        }
        Ok(())
    };
    if c.shadow_first {
        seed_shadow()?;
    }
    if c.engine != "generator" {
        for i in 0..fill_count {
            let k = key(i + if c.work == "growth" { c.keys } else { 0 });
            stamp(&mut input, &k, 0);
            audit.seed(k, &input, c.integer(), c.initial_ttl())?;
        }
        // Probe the populated public path before the start barrier. The fixed
        // workload retains its exact initial state.
        if fill_count > 0 {
            for i in 0..fill_count.min(8192) {
                let k = key(i + if c.work == "growth" { c.keys } else { 0 });
                if c.integer() {
                    assert_eq!(audit.check_counter(&k)?, 0);
                } else {
                    assert!(audit.get(&k)?.is_some());
                }
            }
        }
    }
    if !c.shadow_first {
        seed_shadow()?;
    }
    let preload_ns = pre.elapsed().as_nanos() as u64;
    let mut cdf = Vec::new();
    if c.dist == "zipf" {
        let n = if c.owned_keys() {
            c.keys / c.threads
        } else {
            c.keys
        };
        let mut sum = 0.0;
        for i in 1..=n {
            sum += (i as f64).powf(-0.99);
            cdf.push(sum);
        }
        for x in &mut cdf {
            *x /= sum;
        }
    }
    let warm_gate = Barrier::new(c.threads + 1);
    let ready = Barrier::new(c.threads + 1);
    let go = Barrier::new(c.threads + 1);
    let start = std::sync::OnceLock::new();
    let (tx, rx) = mpsc::channel();
    let mut rows = Vec::new();
    let usage = || resources::usage(std::process::id(), ticks);
    let server = || c.server.map(|pid| resources::usage(pid, ticks));
    let mut peak = resources::Peaks::default();
    let connected: Vec<_> = (0..c.threads).map(|_| s.connect()).collect::<Res<_>>()?;
    let (total_cpu, server_cpu, mem0, mem1, prep_wall) = std::thread::scope(|scope| -> Res<_> {
        for (i, a) in connected.into_iter().enumerate() {
            let tx = tx.clone();
            let (c, r, g, b, f) = (&c, &ready, &go, &start, &cdf);
            let other = shadow.as_ref().map(Shared::connect).transpose()?;
            let wg = &warm_gate;
            scope.spawn(move || {
                let out = run(c, i, a, other, wg, b, r, g, f);
                let _ = tx.send(out);
            });
        }
        drop(tx);
        warm_gate.wait();
        let prep = Instant::now();
        ready.wait();
        let prep_wall = prep.elapsed().as_nanos() as u64;
        let ss = server();
        let before = combined(usage(), ss);
        peak.observe(before);
        let t = cpu(libc::CLOCK_PROCESS_CPUTIME_ID);
        start.set(Instant::now()).unwrap();
        go.wait();
        while rows.len() < c.threads {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(j) => rows.push(j?),
                Err(mpsc::RecvTimeoutError::Timeout) => peak.observe(combined(usage(), server())),
                Err(_) => return Err("premature worker exit".into()),
            }
        }
        let cput = cpu(libc::CLOCK_PROCESS_CPUTIME_ID) - t;
        let se = server();
        let st = match (ss, se) {
            (Some(a), Some(b)) => ((b.cpu_seconds.ok_or("server cpu end")?
                - a.cpu_seconds.ok_or("server cpu start")?)
                * 1e9)
                .round() as u64,
            _ => 0,
        };
        let after = combined(usage(), se);
        peak.observe(after);
        Ok((cput + st, st, before, after, prep_wall))
    })?;
    let ops = c.per * c.threads;
    let wall = rows.iter().map(|w| w.wall).max().unwrap();
    let mut delta = vec![0u32; c.keys];
    let mut h = hist();
    let mut req = hist();
    let mut worker_cpu = 0;
    let mut checked = 0u64;
    rows.sort_by_key(|r| r.id);
    let diag:Vec<_>=rows.iter().map(|r|json!({"thread":r.id,"cpu_ns":r.cpu,"wall_ns":r.wall,"start_lag_ns":r.start_lag,
        "warm_cpu_ns":r.warm_cpu,"warm_wall_ns":r.warm_wall,"minor_faults":r.minflt,"vol_cs":r.vcsw,"invol_cs":r.ivcsw})).collect();
    for w in rows {
        h.add(&w.h)?;
        req.add(&w.request)?;
        worker_cpu += w.cpu;
        checked = checked.wrapping_add(w.checked);
        for (o, n) in delta.iter_mut().zip(w.delta) {
            *o += n;
        }
    }
    if c.engine != "generator" {
        for (i, count) in delta.into_iter().enumerate() {
            let k = key(i);
            if c.integer() {
                assert_eq!(audit.check_counter(&k)?, count as i64);
                continue;
            }
            let absent = (c.empty() && count == 0) || (c.deletions() && count > 0);
            let actual = audit.get(&k)?;
            if absent {
                assert!(actual.is_none(), "unexpected live key {i}");
                continue;
            }
            let version = if matches!(c.work, "replace" | "rmw") {
                (count & 1) as u8
            } else {
                u8::from(count > 0 && c.modifies_bytes(true))
            };
            stamp(&mut input, &k, version);
            assert_eq!(actual.unwrap(), input, "key {i}");
            if c.initial_ttl() || c.work == "ttlset" {
                let ttl = audit.query_ttl(k)?;
                if c.work == "persist" && count > 0 || (c.work == "ttlset" && count == 0) {
                    assert_eq!(ttl, -1);
                } else if (c.work == "renew" || c.work == "ttlset") && count > 0 {
                    assert!(ttl > 3_000_000 && ttl <= 3_600_000);
                } else {
                    assert!(ttl > 1_500_000 && ttl <= 1_800_000);
                }
            }
        }
        if c.work == "growth" {
            for i in c.keys..2 * c.keys {
                let k = key(i);
                stamp(&mut input, &k, 0);
                assert_eq!(audit.get(&k)?.unwrap(), input);
            }
        }
        if c.work == "miss" {
            for i in c.keys..2 * c.keys {
                assert!(audit.get(&key(i))?.is_none());
            }
        }
    }
    drop(audit);
    drop(s);
    drop(shadow);
    let case_cpu = cpu(libc::CLOCK_PROCESS_CPUTIME_ID) - case_cpu;
    let case_wall = case_start.elapsed().as_nanos() as u64;
    println!(
        "{}",
        json!({"path":c.path,"history":c.history,"dual":c.dual,"shadow_first":c.shadow_first,"warm_gate_ns":prep_wall,
        "case_cpu_ns":case_cpu,"case_wall_ns":case_wall,"diag":diag,"mapping":if c.engine=="nazo" {adapter::mapping_fingerprint()} else {0},
        "engine":c.engine,"work":c.work,"threads":c.threads,"keys":c.keys,"bytes":c.size,"dist":c.dist,"seed":c.seed,"sample_every":c.sample,
        "operations":ops,"keys_per_op":if c.batch(){4}else{1},"wall_ns":wall,"cpu_ns":total_cpu,"server_cpu_ns":server_cpu,"worker_cpu_ns":worker_cpu,
        "open_ns":open_ns,"preload_ns":preload_ns,"memory_before":mem0,"memory_after":mem1,"peak":peak,"api":quantiles(&h),"request":quantiles(&req),
        "checked_calls":checked,"errors":0,"oracle_passed":c.engine!="generator","oracle_keys":if matches!(c.work,"growth"|"miss"){c.keys*2}else{c.keys}})
    );
    Ok(())
}

fn main() -> Res<()> {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        17,
        "last args: case list, dual (0/1), shadow filled first (0/1)"
    );
    pin(std::env::var("APP_AUX")?.parse()?);
    for condition in args[14].split(',') {
        let (path, history) = condition.split_once('-').ok_or("expected path-history")?;
        case(&args[..14], path, history, args[15] == "1", args[16] == "1")?;
    }
    Ok(())
}
