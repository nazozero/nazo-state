use super::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Seek, SeekFrom, Write};

type Stamp = Option<SystemTime>;
type Op<'a> = Operation<&'a [u8], &'a [u8]>;

fn key<'a>(op: &Op<'a>) -> &'a [u8] {
    match op {
        Operation::Put { key, .. }
        | Operation::Delete { key }
        | Operation::Field { key, .. }
        | Operation::TimedField { key, .. }
        | Operation::Deadline { key, .. }
        | Operation::Rescue { key, .. } => key,
    }
}
fn scan(
    file: &mut File,
    window: &mut Vec<u8>,
    mut apply: impl FnMut(Op<'_>) -> io::Result<()>,
) -> io::Result<()> {
    file.seek(SeekFrom::Start(0))?;
    crate::journal::research_scan(file, &mut |r, n, crc| {
        if n > byte_recovery::WINDOW {
            return byte_recovery::research_visit(r, n, crc, window, &mut apply);
        }
        for op in byte_recovery::read_buffered(r, n, crc, window)? {
            apply(op)?;
        }
        Ok(())
    })
}
struct Pending {
    final_stamp: Stamp,
    // None if this logical lifetime is absent in the second scan.
    previous: Option<Stamp>,
}
fn replay(
    file: &mut File,
    full: bool,
    wall: SystemTime,
    mono: Instant,
) -> io::Result<(ByteStore, usize, usize)> {
    let mut table = ByteStore::new(64);
    let mut waiting = HashMap::<Vec<u8>, Pending>::new();
    let mut window = Vec::new();
    if full {
        scan(file, &mut window, |op| op.replay(&mut table, wall, mono))?;
        return Ok((table, 1, 0));
    }
    scan(file, &mut window, |op| {
        let k = key(&op);
        match op {
            Operation::Rescue { expires_at, .. } => {
                let at = match expires_at {
                    Some(d) => match recovered_deadline(d, wall, mono)? {
                        Some(at) => Some(at),
                        None => {
                            table.restore(k, None, None);
                            waiting.remove(k);
                            return Ok(());
                        }
                    },
                    None => None,
                };
                if !table.research_change_deadline(k, at) {
                    if let Some(prev) = waiting.get_mut(k) {
                        prev.final_stamp = expires_at;
                    } else {
                        waiting.insert(
                            k.to_vec(),
                            Pending {
                                final_stamp: expires_at,
                                previous: None,
                            },
                        );
                    }
                }
                Ok(())
            }
            Operation::Put { .. } | Operation::Delete { .. } => {
                if !waiting.is_empty() {
                    waiting.remove(k);
                }
                op.replay(&mut table, wall, mono)
            }
            _ => {
                if let Some(prev) = waiting.get_mut(k) {
                    match op {
                        Operation::Field { .. } if prev.final_stamp.is_none() => Ok(()),
                        Operation::TimedField { expires_at, .. }
                            if prev.final_stamp == Some(expires_at) =>
                        {
                            Ok(())
                        }
                        Operation::Deadline { expires_at, .. } => {
                            if expires_at <= wall {
                                waiting.remove(k);
                            } else {
                                prev.final_stamp = Some(expires_at);
                            }
                            Ok(())
                        }
                        _ => Err(invalid("deferred field deadline mismatch")),
                    }
                } else {
                    op.replay(&mut table, wall, mono)
                }
            }
        }
    })?;
    let survivors = waiting.len();
    if survivors == 0 {
        return Ok((table, 1, 0));
    }
    // The opener still owns the same file and private table. Rebuild only
    // unresolved final survivors, honoring all earlier field edits and resets.
    scan(file, &mut window, |op| {
        let k = key(&op);
        let Some(p) = waiting.get_mut(k) else {
            return Ok(());
        };
        match op {
            Operation::Put {
                value, expires_at, ..
            } => {
                table.restore(k, Some(value), None);
                p.previous = Some(expires_at);
            }
            Operation::Delete { .. } => {
                table.restore(k, None, None);
                p.previous = None;
            }
            Operation::Rescue { expires_at, .. } => {
                if p.previous.is_none() {
                    return Err(invalid("rescue lacks a predecessor"));
                }
                p.previous = Some(expires_at);
            }
            Operation::Deadline { expires_at, .. } => {
                if p.previous.is_none() {
                    return Err(invalid("expiry lacks a predecessor"));
                }
                p.previous = Some(Some(expires_at));
            }
            Operation::Field { offset, bytes, .. } => {
                if p.previous != Some(None) {
                    return Err(invalid("permanent field lacks a predecessor"));
                }
                table.restore_field(k, offset, bytes, None, mono)?;
            }
            Operation::TimedField {
                offset,
                bytes,
                expires_at,
                ..
            } => {
                if p.previous != Some(Some(expires_at)) {
                    return Err(invalid("timed field deadline mismatch"));
                }
                table.restore_field(k, offset, bytes, None, mono)?;
            }
        }
        Ok(())
    })?;
    for (k, p) in waiting {
        if p.previous != Some(p.final_stamp) {
            return Err(invalid("unresolved final survivor"));
        }
        if let Some(stamp) = p.final_stamp {
            table.restore_deadline(
                &k,
                recovered_deadline(stamp, wall, mono)?.ok_or_else(|| invalid("dead survivor"))?,
            )?;
        }
    }
    Ok((table, 2, survivors))
}
pub fn run(cpu: impl Fn() -> u64) -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let file = &mut File::open(&args[1])?;
    let wall = SystemTime::UNIX_EPOCH + Duration::from_secs(2_000_000_000);
    let mono = Instant::now();
    let cost = cpu();
    let start = Instant::now();
    let (table, scans, missing) = replay(file, args[2] == "full", wall, mono)?;
    let elapsed = start.elapsed().as_nanos();
    let cost = cpu() - cost;
    let status = std::fs::read_to_string("/proc/self/status")?;
    let peak = status
        .lines()
        .find(|x| x.starts_with("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap();
    let mut out = io::BufWriter::new(File::create(&args[4])?);
    let mut count = 0;
    for i in 0..args[3].parse::<u32>().unwrap() {
        let k = i.to_be_bytes();
        let Some((v, d)) = table.research_row(&k, mono) else {
            continue;
        };
        out.write_all(&(k.len() as u32).to_le_bytes())?;
        out.write_all(&(v.len() as u64).to_le_bytes())?;
        let d = d.map_or(0, |at| {
            (wall + at.duration_since(mono))
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_secs()
        });
        out.write_all(&d.to_le_bytes())?;
        out.write_all(&k)?;
        out.write_all(&v)?;
        count += 1;
    }
    out.flush()?;
    println!("{count},{scans},{missing},{elapsed},{cost},{peak}");
    Ok(())
}
