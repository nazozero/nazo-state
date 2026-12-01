from pathlib import Path

p=Path("research/75-service/src/bin/service-load.rs")
s=p.read_text()

def edit(a,b):
    global s
    assert s.count(a)==1,(a,s.count(a))
    s=s.replace(a,b)

edit("    last: Instant,\n}",'''    last: Instant,
    tid: u64,
    trace: Vec<[u64; 6]>,
}''')
# Put observation allocation before the start barrier; zeroing touches pages.
edit("    cutoff: Instant,\n) -> io::Result<Record> {",'''    cutoff: Instant,
    start: Instant,
    trace: Vec<[u64; 6]>,
) -> io::Result<Record> {''')
edit("        last: cutoff,\n    };",'''        last: cutoff,
        tid: unsafe { libc::syscall(libc::SYS_gettid) } as u64,
        trace,
    };''')
edit("if matches!(cfg.case, Case::Pipe) { 4 } else { 1 }",'''if matches!(cfg.case, Case::Pipe) { cfg.pipeline } else { 1 }''') if s.count("if matches!(cfg.case, Case::Pipe) { 4 } else { 1 }")==1 else None
if '    let width = if matches!(cfg.case, Case::Pipe) { 4 } else { 1 };' in s:
    edit('    let width = if matches!(cfg.case, Case::Pipe) { 4 } else { 1 };','    let width = if matches!(cfg.case, Case::Pipe) { cfg.pipeline } else { 1 };')
if '    let per_batch = if matches!(cfg.case, Case::Pipe) { 4 } else { 1 };' in s:
    edit('    let per_batch = if matches!(cfg.case, Case::Pipe) { 4 } else { 1 };','    let per_batch = if matches!(cfg.case, Case::Pipe) { cfg.pipeline } else { 1 };')
edit("let mut indexes = [0usize; 4];","let mut indexes = [0usize; 32];")
edit("        record.total += 1;",'''        if !record.trace.is_empty() {
            record.trace[record.total] = [
                job.index as u64, ns(job.due.duration_since(start)),
                ns(job.enqueued.duration_since(start)), ns(pop.duration_since(start)),
                ns(sent.duration_since(start)), ns(done.duration_since(start)),
            ];
        }
        record.total += 1;''')
edit("    seed: usize,\n}", "    seed: usize,\n    pipeline: usize,\n    trace: Option<std::path::PathBuf>,\n}")
edit('        9,\n        "ADDRESS PID read|mix|pipe BYTES RATE MS PRODUCER CPUS SEED"', '        11,\n        "ADDRESS PID read|mix|pipe BYTES RATE MS PRODUCER CPUS SEED PIPELINE TRACE_PATH_OR_DASH"')
edit("        seed: argv[8].parse()?,","""        seed: argv[8].parse()?,
        pipeline: argv[9].parse()?,
        trace: (argv[10] != "-").then(|| std::path::PathBuf::from(&argv[10])),
""".rstrip())
edit("    assert_eq!(KEYS % cfg.cpus.len(), 0);",'''    assert_eq!(KEYS % cfg.cpus.len(), 0);
    assert!(cfg.pipeline > 0 && cfg.pipeline <= 32);''')
edit('''                    pin(cpu);
                    barrier.wait();
                    let cutoff = *time.get().unwrap() + Duration::from_millis(config.ms);
                    worker(wire, receive, config, id, cutoff)''','''                    pin(cpu);
                    let trace = if config.trace.is_some() {
                        vec![[0;6]; offered.div_ceil(config.cpus.len())]
                    } else { Vec::new() };
                    barrier.wait();
                    let start = *time.get().unwrap();
                    let cutoff = start + Duration::from_millis(config.ms);
                    worker(wire, receive, config, id, cutoff, start, trace)''')
edit("    for (id, record) in records.into_iter().enumerate() {",'''    let mut trace_file = match &cfg.trace {
        Some(path) => Some(std::io::BufWriter::new(std::fs::OpenOptions::new().write(true).create_new(true).open(path)?)),
        None => None,
    };
    for (id, record) in records.into_iter().enumerate() {
        if let Some(out) = trace_file.as_mut() {
            for row in &record.trace[..record.total] {
                writeln!(out, "{}\\t{}\\t{}\\t{}\\t{}\\t{}\\t{}\\t{}", id, record.tid, row[0],row[1],row[2],row[3],row[4],row[5])?;
            }
        }''')
edit("    let stats: Vec<_> = all.iter()", "    if let Some(out) = trace_file.as_mut() { out.flush()?; }\n    let stats: Vec<_> = all.iter()")

p.write_text(s)

