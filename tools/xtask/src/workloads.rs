//! Keep compiler training, layout samples and the final smoke test separate.
use anyhow::{Context, Result, bail, ensure};
use nazo_state_server::resp_codec::{Frame, Limits, RespVersion, decode, encode};
use std::collections::BTreeSet;
use std::io::{Read, Write};

use crate::training::{Client, command, success};

pub fn execute(phase: &str, client: &mut Client) -> Result<()> {
    match phase {
        "startup" => Ok(()),
        "hot" => hot(client),
        "common" => common(client),
        "warm" | "check" => sweep(client),
        "write" | "sync" | "disk" | "tiered" => durable(client),
        "point" => {
            for _ in 0..8 {
                client.pipeline(["SET k data", "GET k"].into_iter().cycle().take(32))?;
            }
            Ok(())
        }
        "writers" | "everysec" => {
            let addr = client.stream.peer_addr()?;
            writers([
                client,
                &mut Client::connect(addr)?,
                &mut Client::connect(addr)?,
                &mut Client::connect(addr)?,
            ])
        }
        _ => bail!("unknown training phase {phase}"),
    }
}

fn writers<S: Read + Write>(mut clients: [&mut Client<S>; 4]) -> Result<()> {
    for _ in 0..8 {
        for (op, args) in [("SET", "data"), ("HSET", "field data"), ("SADD", "value")] {
            // Let all four clients submit before draining any replies.
            for (i, client) in clients.iter_mut().enumerate() {
                let mut bytes = Vec::new();
                command(&format!("{op} {op}{i} {args}"), &mut bytes)?;
                client.stream.write_all(&bytes.repeat(16))?;
            }
            for client in &mut clients {
                client.drain(16)?;
            }
        }
    }
    Ok(())
}

fn hot(c: &mut Client) -> Result<()> {
    let value = "v".repeat(64);
    let changed = "w".repeat(64);
    for i in 0..128 {
        c.request(&format!("SET {i} {value}"), |r| {
            ensure!(r == Frame::Simple(b"OK"), "SET failed at key {i}");
            Ok(())
        })?;
    }
    for i in 0..512 {
        for op in [
            format!("HSET h {i} 0"),
            format!("SADD s {i}"),
            format!("ZADD z {i} {i}"),
            format!("RPUSH l {i}"),
            format!("XADD x * f {i}"),
        ] {
            c.request(&op, success)?;
        }
    }
    for i in 0..2048 {
        let k = i % 128;
        let update = if i % 2 == 0 { &value } else { &changed };
        let ops = format!(
            "GET {k}\nGET {}\nGET {}\nGET {}\nSET {k} {value}
MGET 0 1 2 3
MSET 0 {value} 1 {update}
EXPIRE {k} 600
TTL {k}
HGET h {k}
HINCRBY h {k} 1
HDEL h {k}
HSET h {k} {i}
SISMEMBER s {k}
SADD s {k}
SREM s {k}
SADD s {k}
ZADD z {i} {k}
ZRANGE z {k} {}
ZSCORE z {k}
LPUSH l {k}
LPOP l
LRANGE l 0 3
XADD x * f {i}
XRANGE x - + COUNT 2",
            k + 1,
            k + 2,
            k + 3,
            k + 3
        );
        c.pipeline(ops.lines())?;
    }
    // Short-lived collections exercise promotion, mutation and removal.
    for n in [8, 128, 512] {
        let fields = pairs(n);
        for i in 0..4096 / n {
            let key = format!("batch:{n}:{i}");
            c.request(&format!("HSET {key} {fields}"), success)?;
            for op in [
                "HGET", "HINCRBY", "HDEL", "SADD", "SADD", "SREM", "LPUSH", "LPOP",
            ] {
                for start in (0..n).step_by(32) {
                    c.pipeline((start..n.min(start + 32)).map(|j| match op {
                        "LPOP" => format!("{op} {key}"),
                        "HINCRBY" => format!("{op} {key} {j} 1"),
                        _ => format!("{op} {key} {j}"),
                    }))?;
                }
            }
        }
    }
    Ok(())
}

fn pairs(n: usize) -> String {
    (0..n)
        .map(|i| format!("{i} {i}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn common(c: &mut Client) -> Result<()> {
    for n in [8, 512] {
        c.request("DEL h s t z l x", success)?;
        for i in 0..n {
            c.request(&format!("XADD x {}-0 f {i}", i + 1), success)?;
        }
        for (op, start) in [("SADD s", 0), ("SADD t", n / 2), ("LPUSH l", 0)] {
            let elements = (start..start + n)
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            c.request(&format!("{op} {elements}"), success)?;
        }
        for op in ["ZADD z", "HSET h"] {
            c.request(&format!("{op} {}", pairs(n)), success)?;
        }
        for line in include_str!("../fixtures/common.txt").lines() {
            c.request(line, success)?;
        }
    }
    for mode in ["NOQUANT", "Q8", "BIN"] {
        let key = format!("vec:{mode}");
        for i in 0..64 {
            let row: Vec<_> = (0..32)
                .flat_map(|j| (((i * 7 + j * 13) % 127 - 63) as f32).to_le_bytes())
                .collect();
            let id = i.to_string();
            let args: [&[u8]; 6] = [
                b"VADD",
                key.as_bytes(),
                b"FP32",
                &row,
                id.as_bytes(),
                mode.as_bytes(),
            ];
            let mut bytes = Vec::new();
            encode(
                &Frame::Array(args.into_iter().map(Frame::Bulk).collect()),
                RespVersion::Resp2,
                &mut bytes,
            )?;
            c.stream.write_all(&bytes)?;
            c.reply(|r| {
                ensure!(matches!(r, Frame::Integer(_)), "VADD {mode} failed: {r:?}");
                Ok(())
            })?;
        }
        for op in [format!("VSIM {key} ELE 0"), format!("VLINKS {key} 0")] {
            c.request(&op, |r| {
                ensure!(matches!(r, Frame::Array(_)), "vector query failed: {r:?}");
                Ok(())
            })?;
        }
    }
    Ok(())
}

fn names(frame: Frame<'_>) -> Result<BTreeSet<String>> {
    let Frame::Array(items) = frame else {
        bail!("expected a command list")
    };
    ensure!(!items.is_empty(), "empty command list");
    items
        .into_iter()
        .map(|item| {
            let Frame::Bulk(name) = item else {
                bail!("invalid command name")
            };
            Ok(std::str::from_utf8(name)?.to_ascii_lowercase())
        })
        .collect()
}

fn next_frame<'a>(input: &mut &'a [u8]) -> Result<(Frame<'a>, &'a [u8])> {
    let (frame, size) =
        decode(input, RespVersion::Resp2, Limits::default())?.context("incomplete PGO fixture")?;
    let (request, rest) = input.split_at(size);
    *input = rest;
    Ok((frame, request))
}

fn sweep(c: &mut Client) -> Result<()> {
    let available = c.request("COMMAND LIST", names)?;
    let mut corpus = include_bytes!("../fixtures/sweep.resp").as_slice();
    let mut missing = names(next_frame(&mut corpus)?.0)?;
    missing.retain(|name| available.contains(name));
    let total = missing.len();
    ensure!(total > 0, "no eligible commands");
    // Generated cases include negative inputs. Count successful roots only.
    while !corpus.is_empty() {
        let (frame, bytes) = next_frame(&mut corpus)?;
        let Frame::Array(args) = frame else {
            bail!("invalid sweep request")
        };
        let Some(Frame::Bulk(name)) = args.first() else {
            bail!("missing sweep command")
        };
        let name = std::str::from_utf8(name)?.to_ascii_lowercase();
        if available.contains(&name) {
            c.stream.write_all(bytes)?;
            if c.reply(|r| Ok(!matches!(r, Frame::Error(_))))? {
                missing.remove(&name);
            }
        }
    }
    for line in include_str!("../fixtures/required.txt").lines() {
        let name = line
            .split_ascii_whitespace()
            .next()
            .context("empty command")?
            .to_ascii_lowercase();
        if name.contains('.') && !available.contains(&name) {
            continue;
        }
        c.request(line, success)?;
        missing.remove(&name);
    }
    println!("Sweep: {} / {total}", total - missing.len());
    ensure!(missing.is_empty(), "no successful scenario for {missing:?}");
    Ok(())
}

fn durable(c: &mut Client) -> Result<()> {
    let value = "v".repeat(64);
    c.pipeline((0..256).map(|i| format!("HSET doc {i} {value}")))?;
    for key in ["counters", "doc"] {
        c.pipeline(std::iter::repeat_n(format!("HINCRBY {key} count 1"), 16))?;
    }
    c.pipeline((0..16).map(|i| format!("HPEXPIRE doc 60000 FIELDS 1 {i}")))?;
    let large = value.repeat(256);
    c.pipeline((0..16).map(|i| format!("SET {i} {large}")))?;
    c.pipeline((0..16).map(|i| format!("GETDEL {i}")))?;
    for i in 0..32 {
        let ops = format!(
            "SET {i} {value}
GET {i}
HSET h {i} {i}
ZADD z {i} {i}
LRANGE l 0 5
SADD s {i}
LPUSH l {i}
HGET h {i}
HDEL h {i}
ZREM z {i}
GETDEL {i}"
        );
        c.pipeline(ops.lines())?;
    }
    Ok(())
}
#[cfg(test)]
#[path = "../tests/unit/workloads.rs"]
mod tests;
