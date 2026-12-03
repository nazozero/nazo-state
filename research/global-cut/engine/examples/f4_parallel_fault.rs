use nazo_shard_persistence::{CheckpointMode, Config, Engine};
use std::{
    env, io,
    io::{BufRead, Write},
    path::Path,
};

fn config() -> Config {
    Config {
        shards: 4,
        ..Config::default()
    }
}

fn key(engine: &Engine, shard: usize) -> Vec<u8> {
    (0..)
        .map(|n| format!("four-way-{n}").into_bytes())
        .find(|bytes| engine.shard_for(bytes) == shard)
        .unwrap()
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    let live = Path::new(&args[2]);
    let archive = Path::new(&args[3]);
    let mode = match env::var("NAZO_F4").unwrap().as_str() {
        "full" => CheckpointMode::FullCopy,
        "reuse" => CheckpointMode::ReuseSnapshot,
        _ => unreachable!(),
    };
    if args[1] == "read" {
        let expected = args[4].parse::<u8>().unwrap();
        let engine = Engine::restore_checkpoint(archive, live, config())?;
        for id in 0..4 {
            engine.read(&key(&engine, id), |v| assert_eq!(v, Some(&[expected][..])));
        }
        return engine.close();
    }
    assert!(std::thread::available_parallelism()?.get() >= 4);
    let engine = Engine::open_sealed(live, config())?;
    let mut input = io::stdin().lock().lines();
    for tag in 1..=2u8 {
        for id in 0..4 {
            engine.try_put(key(&engine, id), vec![tag]).unwrap();
        }
        if tag == 2 {
            assert_eq!(input.next().unwrap()?, "begin");
        }
        let result = engine.save_checkpoint_with(archive, mode);
        if tag == 1 {
            assert_eq!(result?, [1; 4]);
            println!("SAVED_FIRST");
        } else {
            let err = result.expect_err("sibling failure must reach the caller");
            assert_eq!(err.raw_os_error(), Some(28));
            println!("FAILED_ENOSPC");
        }
        io::stdout().flush()?;
    }
    assert_eq!(input.next().unwrap()?, "retry");
    assert_eq!(engine.save_checkpoint_with(archive, mode)?, [2; 4]);
    println!("RETRIED");
    engine.close()
}
