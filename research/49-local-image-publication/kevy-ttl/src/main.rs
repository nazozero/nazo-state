use kevy_store::{SetCondition, Store, set_clock_ns, set_wall_clock_ms};
use std::{fs, io, time::Duration};
fn clock(ms: u64) {
    set_clock_ns(ms * 1_000_000);
    set_wall_clock_ms(ms);
}
fn main() -> io::Result<()> {
    clock(1_000);
    let mut live = Store::new();
    live.set(b"k", b"v".to_vec(), Some(Duration::from_millis(100)), SetCondition::Always);
    let frozen = live.collect_snapshot();
    let mut control = Vec::new();
    kevy_persist::write_snapshot_to(&frozen, &mut control)?;
    clock(1_040);
    let mut delayed = Vec::new();
    kevy_persist::write_snapshot_to(&frozen, &mut delayed)?;
    let aof = std::env::temp_dir().join(format!("nazo49-kevy-ttl-{}.aof", std::process::id()));
    kevy_persist::dump_aof(&aof, &frozen)?;
    let mut deadline = None;
    kevy_persist::replay_aof(&aof, |argv| {
        if &argv[0] == b"PEXPIREAT" {
            deadline = Some(std::str::from_utf8(&argv[2]).unwrap().parse::<i64>().unwrap());
        }
    })?;
    fs::remove_file(aof)?;
    clock(1_120);
    let mut on_time = Store::new();
    let mut late = Store::new();
    kevy_persist::load_snapshot_from(&mut on_time, &control[..])?;
    kevy_persist::load_snapshot_from(&mut late, &delayed[..])?;
    let observed = (live.pttl(b"k"), on_time.pttl(b"k"), late.pttl(b"k"), deadline);
    println!("clock_ms=1120 original_deadline=1100 live_pttl={} control_pttl={} delayed_snapshot_pttl={} delayed_aof_deadline={:?}", observed.0, observed.1, observed.2, observed.3);
    assert_eq!(observed, (-2, -2, 20, Some(1_140)));
    Ok(())
}
