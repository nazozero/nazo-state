from pathlib import Path
p=Path('crates/nazo-state-server/src/reactor.rs')
s=p.read_text()
f='fn sample_clock(id: libc::clockid_t) -> u64 {\n    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };\n    assert_eq!(unsafe { libc::clock_gettime(id, &mut ts) }, 0);\n    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64\n}\n\n'
i=s.index('pub(super) fn run')
s=s[:i]+f+s[i:]
old='    let mut ready = Vec::with_capacity(limit);'
assert s.count(old)==1
s=s.replace(old,old+'\n    let mut trace = std::env::var_os("NSTATE_STEP_TRACE").map(|p| (p, Vec::with_capacity(300_000)));')
old='            if !matches!(peer.step(db, mask), Ok(true)) {'
assert s.count(old)==1
s=s.replace(old,'''            let stamp = trace.as_ref().map(|_| (sample_clock(libc::CLOCK_MONOTONIC), sample_clock(libc::CLOCK_THREAD_CPUTIME_ID)));
            let keep = matches!(peer.step(db, mask), Ok(true));
            if let Some((start, cpu)) = stamp {
                let used = sample_clock(libc::CLOCK_THREAD_CPUTIME_ID)-cpu;
                let end = sample_clock(libc::CLOCK_MONOTONIC);
                trace.as_mut().unwrap().1.push([start, end, used]);
                if !keep {
                    use std::io::Write;
                    let (path, stamps) = trace.take().unwrap();
                    let mut out = std::io::BufWriter::new(std::fs::File::create(&path)?);
                    for row in stamps {
                        for t in row { out.write_all(&t.to_le_bytes())?; }
                    }
                    out.flush()?;
                    std::fs::write(std::path::Path::new(&path).with_extension("ready"), b"")?;
                }
            }
            if !keep {''')
p.write_text(s)
