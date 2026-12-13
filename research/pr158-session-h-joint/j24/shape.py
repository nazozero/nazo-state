"""Only the clock for the access word. Keep the original per-visit and per-CAS sampling."""
from pathlib import Path
p=Path('coarse/crates/nazo-linux-io/src/lib.rs')
p.write_text(p.read_text().rstrip()+'\n\n'+Path('age.rs').read_text().replace('//!','///'))
p=Path('coarse/src/byte_memory/access.rs')
s=p.read_text()
old='''    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed().as_secs() as u32 & 0x00ff_ffff'''
new='''    // Only access age is stored in whole seconds. TTL keeps its own clock.
    #[cfg(target_os = "linux")]
    let elapsed = {
        use nazo_linux_io::coarse_monotonic;
        static START: OnceLock<(Instant, Option<std::time::Duration>)> = OnceLock::new();
        let (fine, coarse) = START.get_or_init(|| (Instant::now(), coarse_monotonic()));
        coarse.and_then(|t| coarse_monotonic().map(|now| now.saturating_sub(t)))
            .unwrap_or_else(|| fine.elapsed())
    };
    #[cfg(not(target_os = "linux"))]
    let elapsed = {
        static ORIGIN: OnceLock<Instant> = OnceLock::new();
        ORIGIN.get_or_init(Instant::now).elapsed()
    };
    elapsed.as_secs() as u32 & 0x00ff_ffff'''
assert s.count(old)==1
p.write_text(s.replace(old,new))
