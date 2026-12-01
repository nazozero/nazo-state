from pathlib import Path

def edit(path, edits):
    p = Path(path)
    s = p.read_text()
    for original, replacement in edits:
        assert s.count(original) == 1, (str(p), original, s.count(original))
        s = s.replace(original, replacement)
    p.write_text(s)

edit("acceptance/closed/config.rs", [
    ("    pub server: Option<PathBuf>,", "    pub fixed_batches: usize,\n    pub fixed_warmup_batches: usize,\n    pub server: Option<PathBuf>,"),
    ("            server: None,", "            fixed_batches: 0,\n            fixed_warmup_batches: 0,\n            server: None,"),
    ('                "--server" =>', '                "--fixed-batches" => num!(fixed_batches),\n                "--fixed-warmup-batches" => num!(fixed_warmup_batches),\n                "--server" =>'),
    ('"throughput", "latency", "sampled", "verify"', '"throughput", "clock", "latency", "sampled", "verify"'),
])
edit("acceptance/closed/main.rs", [
    ("            server: None,", "            fixed_batches: 0,\n            fixed_warmup_batches: 0,\n            server: None,"),
    ('                let latency = timed && c.pass == "latency";', '''                let clock_only = timed && c.pass == "clock";
                let latency = timed && c.pass == "latency";
                let limit = if timed { c.fixed_batches } else { c.fixed_warmup_batches };'''),
    ('''                    if iterations.is_multiple_of(64)
                        && (Instant::now() >= deadline || stop.load(Ordering::Relaxed))
                    {''',
     '''                    if (limit != 0 && iterations == limit as u64)
                        || (iterations.is_multiple_of(64)
                            && ((limit == 0 && Instant::now() >= deadline) || stop.load(Ordering::Relaxed)))
                    {'''),
    ('(latency || (sampled && within_block == sample_offset)).then(Instant::now);',
     '(clock_only || latency || (sampled && within_block == sample_offset)).then(Instant::now);'),
    ('''                        result.latency.record(ns).unwrap();
                        let is_write = match c.workload {
                            Work::Read | Work::Miss => false,
                            Work::TtlRead => c.wire_extra == "renew",
                            Work::Mixed20 | Work::Mixed50 => write,
                            _ => true,
                        };
                        if is_write {
                            result.write_latency.record(ns).unwrap();
                        } else {
                            result.read_latency.record(ns).unwrap();
                        }''',
     '''                        if clock_only {
                            black_box(ns);
                        } else {
                            result.latency.record(ns).unwrap();
                            let is_write = match c.workload {
                                Work::Read | Work::Miss => false,
                                Work::TtlRead => c.wire_extra == "renew",
                                Work::Mixed20 | Work::Mixed50 => write,
                                _ => true,
                            };
                            if is_write {
                                result.write_latency.record(ns).unwrap();
                            } else {
                                result.read_latency.record(ns).unwrap();
                            }
                        }'''),
    ('matches!(c.pass.as_str(),"latency"|"sampled")', 'matches!(c.pass.as_str(),"clock"|"latency"|"sampled")'),
])

