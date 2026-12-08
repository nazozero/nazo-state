//! Native Kevy Embedded control; built only within the pinned acceptance workspace.
use kevy_embedded::{AppendFsync, Config, Store};
use std::error::Error;
use std::hint::black_box;
use std::io::{self, Write};
use std::path::Path;
use std::time::Instant;

fn pause() -> io::Result<()> {
    io::stdout().flush()?;
    io::stdin().read_line(&mut String::new())?;
    Ok(())
}

fn measure(
    count: usize,
    sample_interval: usize,
    mut operation: impl FnMut(usize) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    let mut samples = Vec::with_capacity(count.div_ceil(sample_interval));
    println!("ready");
    pause()?;
    let start = Instant::now();
    for i in 0..count {
        if i.is_multiple_of(sample_interval) {
            let t = Instant::now();
            operation(i)?;
            samples.push(t.elapsed().as_nanos());
        } else {
            operation(i)?;
        }
    }
    let elapsed = start.elapsed().as_nanos();
    samples.sort_unstable();
    let rank = (samples.len() * 99).div_ceil(100) - 1;
    println!(
        "{{\"count\":{count},\"wall_ns\":{elapsed},\"p99_ns\":{},\"samples\":{}}}",
        samples[rank],
        samples.len()
    );
    pause()?;
    Ok(())
}

fn config() -> Config {
    Config::default()
        .with_shards(nazo_state::default_shard_count())
        .with_ttl_reaper_manual()
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args[0] == "memory" {
        let store = Store::open(config())?;
        let keys: Vec<_> = (0..1024u64).map(u64::to_le_bytes).collect();
        for key in &keys {
            store.set(key, b"value")?;
        }
        measure(1_048_576, 251, |i| {
            let key = &keys[(i * 101) % keys.len()];
            assert!(store.get_with(key, |v| black_box(v) == Some(b"value"))?);
            Ok(())
        })?;
    } else {
        assert_eq!(args[0], "sync");
        let path = Path::new(&args[1]);
        let open = || {
            Store::open(
                config()
                    .with_persist(path)
                    .with_appendfsync(AppendFsync::Always),
            )
        };
        let store = open()?;
        measure(256, 1, |index| {
            store.set(&(index as u64).to_le_bytes(), &vec![index as u8; 1024])?;
            Ok(())
        })?;
        drop(store);
        let reopened = open()?;
        for i in 0..256u64 {
            assert!(reopened.get_with(&i.to_le_bytes(), |v| v == Some(&[i as u8; 1024]))?);
        }
    }
    Ok(())
}
