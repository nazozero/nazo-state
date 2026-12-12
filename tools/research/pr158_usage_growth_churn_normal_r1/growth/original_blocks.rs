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
fn x() -> &'static [u8] {
    static X: OnceLock<Vec<u8>> = OnceLock::new();
    X.get_or_init(|| vec![b'x'; setting("VALUE_BYTES", 32)])
}
fn y() -> &'static [u8] {
    static Y: OnceLock<Vec<u8>> = OnceLock::new();
    Y.get_or_init(|| vec![b'y'; setting("VALUE_BYTES", 32)])
}
fn val(i: usize) -> &'static [u8] {
    if i % 7 == 0 || i % 7 == 1 || i % 7 == 3 {
        y()
    } else {
        x()
    }
}
fn bulk(out: &mut Vec<u8>, val: &[u8]) {
    write!(out, "${}\r\n", val.len()).unwrap();
    out.extend(val);
    out.extend(b"\r\n");
}
fn key(i: usize) -> Vec<u8> {
    let mut key = format!("{}k{i:07}", std::env::var("OWNER").unwrap_or_default()).into_bytes();
    key.resize(setting("KEY_BYTES", 8).max(key.len()), b'k');
    key
}
