//! Absolute-clock open-loop RESP client. The receiving thread never gates the sender.
use std::env;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

const REQUEST: &[u8] = b"*1\r\n$4\r\nPING\r\n";
const REPLY: &[u8] = b"+PONG\r\n";

fn command() -> io::Result<()> {
    let mut line = String::new();
    if io::stdin().read_line(&mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

fn mark(s: &str) -> io::Result<()> {
    println!("{s}");
    io::stdout().flush()
}

fn receive(mut stream: TcpStream, capacity: usize) -> io::Result<Vec<Instant>> {
    let mut received = Vec::with_capacity(capacity);
    let mut offset = 0;
    let mut buf = [0; 4096];
    loop {
        let n = stream.read(&mut buf)?;
        let at = Instant::now();
        if n == 0 { break; }
        for &b in &buf[..n] {
            assert_eq!(b, REPLY[offset], "ordered RESP bytes");
            offset += 1;
            if offset == REPLY.len() {
                offset = 0;
                received.push(at);
            }
        }
    }
    assert_eq!(offset, 0, "partial reply at EOF");
    Ok(received)
}

fn p99(sorted: &[u64], denominator: usize) -> String {
    let idx = (99 * denominator).div_ceil(100) - 1;
    sorted.get(idx).map_or_else(|| "null".to_owned(), u64::to_string)
}

fn main() -> io::Result<()> {
    let a: Vec<_> = env::args().collect();
    let period = Duration::from_micros(a[2].parse().unwrap());
    let slots: u32 = a[3].parse().unwrap();
    let depth: usize = a[4].parse().unwrap();
    let planned = slots as usize * depth;
    let request = REQUEST.repeat(depth);
    let mut stream = TcpStream::connect(&a[1])?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut warm = [0; 7];
    for _ in 0..32 {
        stream.write_all(REQUEST)?;
        stream.read_exact(&mut warm)?;
        assert_eq!(&warm, REPLY);
    }
    let socket = stream.try_clone()?;
    let reader = thread::spawn(move || receive(socket, planned));
    let mut sent = Vec::with_capacity(slots as usize);
    mark("READY")?;
    command()?;

    let start = Instant::now();
    let mut slot = 0;
    while slot < slots {
        let due = start + period * slot;
        while Instant::now() < due { std::hint::spin_loop(); }
        let actual = Instant::now();
        if actual - due >= period {
            // Every expired slot counts as a missing reply. Resume at the next future slot.
            let expired = ((actual - start).as_nanos() / period.as_nanos()) + 1;
            slot = expired.min(u128::from(slots)) as u32;
            continue;
        }
        stream.write_all(&request)?;
        sent.push((due, actual));
        slot += 1;
    }
    stream.shutdown(Shutdown::Write)?;
    let received = reader.join().expect("receiver thread")?;
    assert_eq!(received.len(), sent.len() * depth, "unanswered accepted requests");
    assert!(!received.is_empty());
    let elapsed = received.last().unwrap().duration_since(start).as_nanos() as u64;
    // Parent samples both process CPU clocks before any percentile sorting.
    mark("DONE")?;
    command()?;

    let mut rtt = Vec::with_capacity(received.len());
    let mut scheduled = Vec::with_capacity(received.len());
    let mut late = Vec::with_capacity(sent.len());
    let mut gap = Vec::with_capacity(sent.len());
    for (timestamps, batch) in sent.iter().zip(received.chunks_exact(depth)) {
        let &(due, actual) = timestamps;
        late.push((actual - due).as_nanos() as u64);
        for &done in batch {
            rtt.push((done - actual).as_nanos() as u64);
            scheduled.push((done - due).as_nanos() as u64);
        }
    }
    for pair in sent.windows(2) {
        gap.push((pair[1].1 - pair[0].1).as_nanos() as u64);
    }
    for values in [&mut late, &mut gap, &mut scheduled, &mut rtt] {
        values.sort_unstable();
    }
    let delivered = received.len();
    let omitted = planned - delivered;
    println!(concat!("{{\"planned\":{},\"delivered\":{},\"dropped\":{},\"wall_ns\":{},",
        "\"p99_send_late_ns\":{},\"p99_actual_gap_ns\":{},\"p99_rtt_ns\":{},",
        "\"p99_scheduled_delivered_ns\":{},\"p99_scheduled_all_ns\":{},",
        "\"full_p99_available\":{},\"drop_at_least_1pct\":{}}}"),
        planned, delivered, omitted, elapsed, p99(&late, sent.len()), p99(&gap, gap.len()),
        p99(&rtt, delivered), p99(&scheduled, delivered), p99(&scheduled, planned),
        scheduled.len() >= (99 * planned).div_ceil(100), omitted * 100 >= planned);
    Ok(())
}
