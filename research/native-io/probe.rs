//! Copied into each measured revision's examples by run.py.
use nazo_state::{NazoState, PersistentStore};
use std::hint::black_box;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

fn report(start: Instant, count: usize, mut nanos: Vec<u128>) {
    let elapsed = start.elapsed().as_nanos();
    if std::env::var_os("NAZO_PROBE_SPLIT_METER").is_some() {
        println!("stopped");
        await_meter();
    }
    nanos.sort_unstable();
    let rank = (nanos.len() * 99).div_ceil(100) - 1;
    let tail = if nanos.len() >= 10_000 {
        nanos[(nanos.len() * 999).div_ceil(1000) - 1].to_string()
    } else {
        "null".to_owned()
    };
    println!(
        "{{\"count\":{count},\"wall_ns\":{elapsed},\"p99_ns\":{},\"p999_ns\":{tail},\"samples\":{}}}",
        nanos[rank],
        nanos.len()
    );
}

fn packets(client: usize, depth: usize, bytes: usize, mixed: bool) -> Vec<(Vec<u8>, Vec<u8>)> {
    let get = b"*2\r\n$3\r\nGET\r\n$1\r\nk\r\n";
    let mut bulk = format!("${bytes}\r\n").into_bytes();
    bulk.resize(bulk.len() + bytes, b'v');
    bulk.extend_from_slice(b"\r\n");
    if !mixed {
        return vec![(get.repeat(depth), bulk.repeat(depth))];
    }
    // One SET per five commands across batch boundaries. Each writer owns its
    // keys; the same key appears after five batches with the opposite value.
    (0..10)
        .map(|batch| {
            let (mut request, mut reply) = (Vec::new(), Vec::new());
            for slot in 0..depth {
                if (batch * depth + slot) % 5 == 0 {
                    let key = format!("writer:{client}:{slot}");
                    write!(
                        request,
                        "*3\r\n$3\r\nSET\r\n${}\r\n{key}\r\n${bytes}\r\n",
                        key.len()
                    )
                    .unwrap();
                    request.resize(request.len() + bytes, b'a' + (batch % 2) as u8);
                    request.extend_from_slice(b"\r\n");
                    reply.extend_from_slice(b"+OK\r\n");
                } else {
                    request.extend_from_slice(get);
                    reply.extend_from_slice(&bulk);
                }
            }
            (request, reply)
        })
        .collect()
}

fn tcp(
    addr: &str,
    clients: usize,
    depth: usize,
    rounds: usize,
    value_len: usize,
    mixed: bool,
) -> io::Result<()> {
    let gate = Arc::new(Barrier::new(clients + 1));
    let mut clients_tasks = Vec::new();
    for _ in 0..clients {
        // Fail before spawning a thread if admission is unavailable.
        let stream = TcpStream::connect(addr)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(8)))?;
        stream.set_write_timeout(Some(Duration::from_secs(8)))?;
        clients_tasks.push(stream);
    }
    let threads: Vec<_> = clients_tasks
        .into_iter()
        .enumerate()
        .map(|(client, mut stream)| {
            let gate = gate.clone();
            let packets = packets(client, depth, value_len, mixed);
            thread::spawn(move || -> io::Result<Vec<u128>> {
                let reply_max = packets.iter().map(|(_, reply)| reply.len()).max().unwrap();
                let mut storage = vec![0; reply_max];
                let mut samples = Vec::with_capacity(rounds);
                gate.wait();
                for index in 0..rounds {
                    let (request, expected) = &packets[index % packets.len()];
                    let buf = &mut storage[..expected.len()];
                    let now = Instant::now();
                    stream.write_all(request)?;
                    stream.read_exact(buf)?;
                    samples.push(now.elapsed().as_nanos());
                    assert_eq!(buf, expected.as_slice(), "invalid reply");
                }
                Ok(samples)
            })
        })
        .collect();
    let start = Instant::now();
    gate.wait();
    let mut latency = Vec::with_capacity(clients * rounds);
    for worker in threads {
        latency.extend(worker.join().unwrap()?);
    }
    report(start, clients * rounds * depth, latency);
    Ok(())
}

// Keep the sole admitted peer for setup, warm-up and the measured requests.
fn tcp_single(addr: &str, rounds: usize, value_len: usize) -> io::Result<()> {
    let mut stream = TcpStream::connect(addr)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(8)))?;
    stream.set_write_timeout(Some(Duration::from_secs(8)))?;
    let (get, value) = packets(0, 1, value_len, false).pop().unwrap();
    let mut set = b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n".to_vec();
    set.extend_from_slice(&value);
    let mut buffer = vec![0; value.len().max(7)];
    let mut exchange = |request: &[u8], expected: &[u8]| -> io::Result<()> {
        stream.write_all(request)?;
        let reply = &mut buffer[..expected.len()];
        stream.read_exact(reply)?;
        assert_eq!(reply, expected, "invalid reply");
        Ok(())
    };
    let stage = |name, err: io::Error| io::Error::new(err.kind(), format!("{name}: {err}"));
    exchange(b"*1\r\n$4\r\nPING\r\n", b"+PONG\r\n").map_err(|e| stage("initial PING", e))?;
    exchange(&set, b"+OK\r\n").map_err(|e| stage("seed SET", e))?;
    for _ in 0..80 {
        exchange(&get, &value).map_err(|e| stage("warm-up GET", e))?;
    }
    let mut samples = Vec::with_capacity(rounds);
    start_meter();
    let start = Instant::now();
    for _ in 0..rounds {
        let now = Instant::now();
        exchange(&get, &value).map_err(|e| stage("measured GET", e))?;
        samples.push(now.elapsed().as_nanos());
    }
    report(start, rounds, samples);
    await_meter();
    Ok(())
}

fn await_meter() {
    io::stdout().flush().unwrap();
    let mut ack = String::new();
    io::stdin().read_line(&mut ack).unwrap();
}

fn start_meter() {
    println!("ready");
    await_meter();
}

fn embedded_memory(count: usize) {
    let db = NazoState::new();
    let store = db.bytes("work");
    let keys: Vec<_> = (0..1024u64).map(u64::to_le_bytes).collect();
    for key in &keys {
        store.set(key, b"value");
    }
    let mut samples = Vec::with_capacity(count.div_ceil(251));
    start_meter();
    let start = Instant::now();
    for i in 0..count {
        let key = &keys[(i * 101) % keys.len()];
        if i.is_multiple_of(251) {
            let t = Instant::now();
            assert!(store.read(key, |v| black_box(v) == Some(b"value")));
            samples.push(t.elapsed().as_nanos());
        } else {
            assert!(store.read(key, |v| black_box(v) == Some(b"value")));
        }
    }
    report(start, count, samples);
    await_meter();
}

fn embedded_wal<const SYNC: bool>(path: &Path, count: usize) -> io::Result<()> {
    let store = PersistentStore::<SYNC>::open(path)?;
    let mut samples = Vec::with_capacity(count);
    start_meter();
    let start = Instant::now();
    for index in 0..count as u64 {
        let t = Instant::now();
        store.insert(index.to_le_bytes().to_vec(), vec![index as u8; 1024])?;
        samples.push(t.elapsed().as_nanos());
    }
    report(start, count, samples);
    await_meter();
    drop(store);
    let store = PersistentStore::<SYNC>::open(path)?;
    for index in 0..count as u64 {
        store.read(&index.to_le_bytes(), |v| {
            assert_eq!(v.unwrap(), &[index as u8; 1024])
        })?;
    }
    store.checkpoint()?;
    drop(store);
    let store = PersistentStore::<SYNC>::open(path)?;
    for index in 0..count as u64 {
        store.read(&index.to_le_bytes(), |v| {
            assert_eq!(v.unwrap(), &[index as u8; 1024])
        })?;
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args[0].as_str() {
        "tcp-single" => tcp_single(&args[1], args[2].parse().unwrap(), args[3].parse().unwrap()),
        "tcp" | "tcp-mixed" => tcp(
            &args[1],
            args[2].parse().unwrap(),
            args[3].parse().unwrap(),
            args[4].parse().unwrap(),
            args[5].parse().unwrap(),
            args[0] == "tcp-mixed",
        ),
        "memory" => {
            embedded_memory(args.get(2).map_or(1_048_576, |n| n.parse().unwrap()));
            Ok(())
        }
        "write" | "sync" => {
            let path = Path::new(&args[1]);
            let count = args.get(2).map_or(256, |n| n.parse().unwrap());
            if args[0] == "sync" {
                embedded_wal::<true>(path, count)
            } else {
                embedded_wal::<false>(path, count)
            }
        }
        _ => unreachable!(),
    }
}
