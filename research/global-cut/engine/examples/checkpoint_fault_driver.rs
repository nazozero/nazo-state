use nazo_shard_persistence::{CheckpointMode, Config, Engine};
use std::env;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

const SHARDS: usize = 2;

fn config() -> Config {
    Config {
        shards: SHARDS,
        snapshot_wal_bytes: 4096,
        ..Config::default()
    }
}

fn key(engine: &Engine, shard: usize, field: &str) -> Vec<u8> {
    (0..)
        .map(|i| format!("shard-{shard}-{field}-{i}").into_bytes())
        .find(|k| engine.shard_for(k) == shard)
        .unwrap()
}

fn value(field: &str, shard: usize, tag: u8) -> Vec<u8> {
    format!("{field}-{shard}-gen-{tag}").into_bytes()
}

fn mutate(engine: &Engine, tag: u8) {
    for id in 0..SHARDS {
        engine
            .try_put(key(engine, id, "always"), value("always", id, tag))
            .unwrap();
        let (present, gone) = if tag % 2 == 1 {
            ("odd", "even")
        } else {
            ("even", "odd")
        };
        engine
            .try_put(key(engine, id, present), value(present, id, tag))
            .unwrap();
        engine.try_delete(key(engine, id, gone)).unwrap();
    }
}

fn rotate(engine: &Engine, tag: u8) {
    let prior: Vec<_> = (0..SHARDS).map(|id| engine.stats(id).snapshots).collect();
    for id in 0..SHARDS {
        engine
            .try_put(key(engine, id, "pad"), vec![tag; 8192])
            .unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(12);
    while (0..SHARDS).any(|id| engine.stats(id).snapshots <= prior[id]) {
        assert!(Instant::now() < deadline, "worker did not rotate");
        thread::sleep(Duration::from_millis(1));
    }
}

fn check(engine: &Engine, tag: u8, pad: u8) {
    for id in 0..SHARDS {
        let (present, gone) = if tag % 2 == 1 {
            ("odd", "even")
        } else {
            ("even", "odd")
        };
        for (field, expected) in [
            ("always", Some(value("always", id, tag))),
            (present, Some(value(present, id, tag))),
            (gone, None),
            ("pad", Some(vec![pad; 8192])),
        ] {
            engine.read(&key(engine, id, field), |v| {
                assert!(
                    v == expected.as_deref(),
                    "shard {id} key {field} wrong for generation {tag}/{pad}"
                )
            });
        }
    }
}

fn mode() -> Option<CheckpointMode> {
    env::var("NAZO_F4").ok().map(|v| match v.as_str() {
        "full" => CheckpointMode::FullCopy,
        "reuse" => CheckpointMode::ReuseSnapshot,
        _ => panic!("unknown NAZO_F4 mode"),
    })
}
fn open(live: &Path) -> io::Result<Engine> {
    if mode().is_some() {
        Engine::open_sealed(live, config())
    } else {
        Engine::open(live, config())
    }
}
fn save(engine: &Engine, archive: &Path) -> io::Result<Vec<u64>> {
    engine.save_checkpoint_with(archive, mode().unwrap_or(CheckpointMode::FullCopy))
}
fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    let live = Path::new(&args[2]);
    let archive = Path::new(&args[3]);
    match args[1].as_str() {
        "session" => {
            let engine = open(live)?;
            println!("OPEN");
            io::stdout().flush()?;
            for line in io::stdin().lock().lines() {
                let line = line?;
                let words: Vec<_> = line.split_whitespace().collect();
                match words.as_slice() {
                    ["set", tag] => mutate(&engine, tag.parse().unwrap()),
                    ["rotate", tag] => rotate(&engine, tag.parse().unwrap()),
                    ["rotate-during-save"] => {
                        let ready = env::var("CHECKPOINT_PIN_READY").unwrap();
                        let resume = env::var("CHECKPOINT_PIN_RESUME").unwrap();
                        let cuts = thread::scope(|scope| {
                            let saving = scope.spawn(|| save(&engine, archive));
                            let deadline = Instant::now() + Duration::from_secs(12);
                            while !Path::new(&ready).exists() {
                                assert!(Instant::now() < deadline, "pin copy barrier missed");
                                thread::sleep(Duration::from_millis(1));
                            }
                            rotate(&engine, 20);
                            rotate(&engine, 21);
                            mutate(&engine, 21);
                            std::fs::write(resume, b"resume").unwrap();
                            saving.join().unwrap()
                        })?;
                        println!("SAVED {cuts:?}");
                        io::stdout().flush()?;
                        continue;
                    }
                    ["save"] => {
                        let cuts = save(&engine, archive)?;
                        println!("SAVED {cuts:?}");
                        io::stdout().flush()?;
                        continue;
                    }
                    ["quit"] => break,
                    _ => panic!("unknown command {line}"),
                }
                println!("OK {line}");
                io::stdout().flush()?;
            }
            engine.close()
        }
        "read-live" => {
            let engine = open(live)?;
            check(&engine, args[4].parse().unwrap(), args[5].parse().unwrap());
            engine.close()
        }
        "restore-continue" => {
            let engine = Engine::restore_checkpoint(archive, live, config())?;
            check(&engine, args[4].parse().unwrap(), args[5].parse().unwrap());
            rotate(&engine, 30);
            rotate(&engine, 31);
            mutate(&engine, 31);
            save(&engine, Path::new(&args[6]))?;
            engine.close()
        }
        "empty" => {
            let engine = open(live)?;
            for id in 0..SHARDS {
                assert_eq!(engine.stats(id).sequence, 0);
                for field in ["always", "pad", "odd", "even"] {
                    engine.read(&key(&engine, id, field), |v| assert!(v.is_none()));
                }
            }
            println!("OPEN_EMPTY");
            engine.close()
        }
        "check" => {
            let engine = Engine::restore_checkpoint(archive, live, config())?;
            check(&engine, args[4].parse().unwrap(), args[5].parse().unwrap());
            engine.close()
        }
        "reject" => match Engine::restore_checkpoint(archive, live, config()) {
            Ok(_) => Err(io::Error::other("corrupt checkpoint was accepted")),
            Err(e) => {
                println!("REJECTED {:?} {e}", e.kind());
                Ok(())
            }
        },
        _ => panic!("unknown operation"),
    }
}
