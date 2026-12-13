from pathlib import Path
p=Path('stable/crates/nazo-linux-io/src/lib.rs')
p.write_text(p.read_text().rstrip()+'\n\n'+Path('stable.rs').read_text())
p=Path('stable/src/byte_memory/access.rs')
s=p.read_text()
old='''    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed().as_secs() as u32 & 0x00ff_ffff'''
new='''    // Only access age is stored in whole seconds. TTL keeps its own clock.
    #[cfg(target_os = "linux")]
    let elapsed = {
        static ORIGIN: OnceLock<std::time::Duration> = OnceLock::new();
        let now = nazo_linux_io::monotonic_tick();
        now.saturating_sub(*ORIGIN.get_or_init(|| now))
    };
    #[cfg(not(target_os = "linux"))]
    let elapsed = {
        static ORIGIN: OnceLock<Instant> = OnceLock::new();
        ORIGIN.get_or_init(Instant::now).elapsed()
    };
    elapsed.as_secs() as u32 & 0x00ff_ffff'''
assert s.count(old)==1
p.write_text(s.replace(old,new))
