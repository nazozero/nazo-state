use serde_json::{Value, json};
use std::time::Instant;

#[cfg(feature = "census")]
mod allocation {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub static ALLOC: AtomicU64 = AtomicU64::new(0);
    pub static FREE: AtomicU64 = AtomicU64::new(0);
    pub static REALLOC: AtomicU64 = AtomicU64::new(0);
    pub static BYTES: AtomicU64 = AtomicU64::new(0);
    pub static FREED: AtomicU64 = AtomicU64::new(0);
    pub static LIVE: AtomicU64 = AtomicU64::new(0);
    pub static PEAK: AtomicU64 = AtomicU64::new(0);
    fn added(n: usize) {
        BYTES.fetch_add(n as u64, Relaxed);
        let live = LIVE.fetch_add(n as u64, Relaxed) + n as u64;
        PEAK.fetch_max(live, Relaxed);
    }
    fn removed(n: usize) {
        FREED.fetch_add(n as u64, Relaxed);
        LIVE.fetch_sub(n as u64, Relaxed);
    }
    pub struct Counting;
    // Delegate each valid allocation operation unchanged to the system allocator.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            let p = unsafe { System.alloc(l) };
            if !p.is_null() {
                ALLOC.fetch_add(1, Relaxed);
                added(l.size());
            }
            p
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            let p = unsafe { System.alloc_zeroed(l) };
            if !p.is_null() {
                ALLOC.fetch_add(1, Relaxed);
                added(l.size());
            }
            p
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { System.dealloc(p, l) };
            FREE.fetch_add(1, Relaxed);
            removed(l.size());
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            let q = unsafe { System.realloc(p, l, n) };
            if !q.is_null() {
                REALLOC.fetch_add(1, Relaxed);
                removed(l.size());
                added(n);
            }
            q
        }
    }
}
#[cfg(feature = "census")]
#[global_allocator]
static ALLOCATOR: allocation::Counting = allocation::Counting;

#[derive(Clone, Copy, Default)]
struct Count {
    alloc: u64,
    free: u64,
    realloc: u64,
    bytes: u64,
    freed: u64,
    live: u64,
    peak: u64,
}
fn count() -> Count {
    #[cfg(feature = "census")]
    {
        use allocation::*;
        use std::sync::atomic::Ordering::Relaxed;
        Count {
            alloc: ALLOC.load(Relaxed),
            free: FREE.load(Relaxed),
            realloc: REALLOC.load(Relaxed),
            bytes: BYTES.load(Relaxed),
            freed: FREED.load(Relaxed),
            live: LIVE.load(Relaxed),
            peak: PEAK.load(Relaxed),
        }
    }
    #[cfg(not(feature = "census"))]
    Count::default()
}
fn reset_peak() {
    #[cfg(feature = "census")]
    {
        use std::sync::atomic::Ordering::Relaxed;
        allocation::PEAK.store(allocation::LIVE.load(Relaxed), Relaxed);
    }
}
fn cpu() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // clock_gettime writes only this initialized timespec.
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut time) },
        0
    );
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}
pub fn memory() -> Value {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let field = |s: &str, p: &str| -> Option<u64> {
        s.lines()
            .find_map(|l| l.strip_prefix(p)?.split_whitespace().next()?.parse().ok())
    };
    json!({"rss_kib":field(&status,"VmRSS:"),"pss_kib":field(&rollup,"Pss:"),
        "vmhwm_kib":field(&status,"VmHWM:"),"mapped_reservation_bytes":kevy_madvise::mapped_bytes()})
}
fn histogram(mut values: Vec<u64>) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    values.sort_unstable();
    let n = values.len();
    let q = |p: usize, d: usize| values[(n * p).div_ceil(d) - 1];
    let mut bins: Vec<(u64, u64)> = Vec::new();
    for &x in &values {
        if let Some(last) = bins.last_mut().filter(|b| b.0 == x) {
            last.1 += 1;
        } else {
            bins.push((x, 1));
        }
    }
    json!({"n":n,"p50_ns":(n>=2).then(||q(1,2)),"p95_ns":(n>=1000).then(||q(95,100)),"p99_ns":(n>=10_000).then(||q(99,100)),
        "p999_ns":(n>=100_000).then(||q(999,1000)),"max_ns":values[n-1],"bins":bins})
}
pub struct Phase {
    name: &'static str,
    calls: usize,
    logical_ops: usize,
    unit: &'static str,
    wall_ns: u64,
    cpu_ns: u64,
    checksum: u64,
    before: Count,
    after: Count,
    samples: Vec<u64>,
    memory: Value,
}
pub struct Reporter {
    latency: bool,
    base_live: u64,
    wall_ns: u64,
    cpu_ns: u64,
    logical_ops: usize,
    phases: usize,
}
impl Reporter {
    pub fn new(latency: bool) -> Self {
        Self {
            latency,
            base_live: count().live,
            wall_ns: 0,
            cpu_ns: 0,
            logical_ops: 0,
            phases: 0,
        }
    }
    pub fn measure(
        &self,
        name: &'static str,
        calls: usize,
        logical_ops: usize,
        unit: &'static str,
        mut action: impl FnMut(usize) -> u64,
    ) -> Phase {
        let mut samples = Vec::with_capacity(if self.latency { calls } else { 0 });
        reset_peak();
        let before = count();
        let cpu_start = cpu();
        let start = Instant::now();
        let mut checksum = 0_u64;
        for i in 0..calls {
            if self.latency {
                let t = Instant::now();
                let value = action(i);
                let elapsed = t.elapsed().as_nanos() as u64;
                samples.push(elapsed);
                checksum = checksum.wrapping_add(std::hint::black_box(value));
            } else {
                checksum = checksum.wrapping_add(std::hint::black_box(action(i)));
            }
        }
        let wall_ns = start.elapsed().as_nanos() as u64;
        let cpu_ns = cpu() - cpu_start;
        let after = count();
        let memory = memory();
        Phase {
            name,
            calls,
            logical_ops,
            unit,
            wall_ns,
            cpu_ns,
            checksum,
            before,
            after,
            samples,
            memory,
        }
    }
    pub fn emit(&mut self, p: Phase, geometry: Value, include_total: bool) {
        if include_total {
            self.wall_ns += p.wall_ns;
            self.cpu_ns += p.cpu_ns;
            self.logical_ops += p.logical_ops;
            self.phases += 1;
        }
        let a = p.after;
        let b = p.before;
        let allocation = cfg!(feature="census").then(||json!({
            "allocations":a.alloc-b.alloc,"deallocations":a.free-b.free,"reallocations":a.realloc-b.realloc,
            "requested_allocated":a.bytes-b.bytes,"requested_freed":a.freed-b.freed,
            "phase_live_delta":a.live as i128-b.live as i128,
            "net_live_vs_fixtures":a.live as i128-self.base_live as i128-(p.samples.capacity()*8) as i128,
            "phase_peak_vs_fixtures":a.peak as i128-self.base_live as i128-(p.samples.capacity()*8) as i128
        }));
        println!(
            "{}",
            json!({"kind":"phase","phase":p.name,"calls":p.calls,"logical_ops":p.logical_ops,
            "unit":p.unit,"wall_ns":p.wall_ns,"cpu_ns":p.cpu_ns,"checksum":p.checksum,
            "allocation":allocation,"memory":p.memory,"geometry":geometry,"latency":histogram(p.samples)})
        );
    }
    pub fn finish(&self) {
        println!(
            "{}",
            json!({"kind":"total","measured_phases":self.phases,"logical_ops":self.logical_ops,
            "wall_ns":self.wall_ns,"cpu_ns":self.cpu_ns,"oracle":"all identities and payload bytes verified after every state-changing phase",
            "scope":"sum of named operation phases including construction, maintenance and regrowth; excludes fixture creation, validation, reporting and final handle close"})
        );
    }
}
