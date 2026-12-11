//! Complete public cache-hit preparation is timed by the unchanged outer loop.
use super::*;

pub(super) const MARKER: &[u8] = &[
    0, 255, 13, 10, 127, 128, 1, 254, 0, 255, 13, 10, 127, 128, 1, 254, 0, 255, 13, 10, 127, 128,
    1, 254, 0, 255, 13, 10, 127, 128, 1, 254,
];

pub(super) fn shape(name: &str) -> Option<(usize, bool, bool)> {
    Some(match name {
        "evalsha_read_8" => (8, false, false),
        "evalsha_read_128" => (128, false, false),
        "evalsha_read_512" => (512, false, false),
        "evalsha_ro_8" => (8, true, false),
        "evalsha_ro_128" => (128, true, false),
        "evalsha_ro_512" => (512, true, false),
        "evalsha_write_128" => (128, false, true),
        _ => return None,
    })
}

fn expected(steps: usize) -> i64 {
    match steps {
        8 => 372_461,
        128 => 391_243,
        512 => 668_634,
        _ => unreachable!("only frozen useful source sizes are selected"),
    }
}

pub(super) fn source(name: &str) -> Option<String> {
    let (steps, readonly, writes) = shape(name)?;
    let mut source = if readonly {
        String::from("#!lua flags=no-writes\n")
    } else {
        String::new()
    };
    source.push_str("local x=tonumber(ARGV[1])\n");
    for step in 1..=steps {
        source.push_str(&format!("x=(x*33+{step})%1000003\n"));
    }
    let operation = if writes { "INCR" } else { "GET" };
    source.push_str(&format!(
        "return {{x,redis.call('{operation}',KEYS[1]),ARGV[2]}}"
    ));
    Some(source)
}

pub(super) fn prepare(
    options: &Options,
    request: &mut impl FnMut(&[&[u8]], &[u8]) -> RequestResult,
) -> io::Result<Vec<Vec<u8>>> {
    let (_, readonly, _) =
        shape(&options.workload).ok_or_else(|| invalid("unknown identity workload"))?;
    let source = source(&options.workload).unwrap();
    let digest = format!("{:x}", Sha1::digest(source.as_bytes()));
    expect_bulk(
        &command(request, &[b"SCRIPT", b"LOAD", source.as_bytes()])?,
        digest.as_bytes(),
    )?;
    expect_bytes(
        &command(request, &[b"SCRIPT", b"EXISTS", digest.as_bytes()])?,
        b"*1\r\n:1\r\n",
    )?;
    let verb = if readonly {
        b"EVALSHA_RO".as_slice()
    } else {
        b"EVALSHA".as_slice()
    };
    Ok([verb, digest.as_bytes(), b"1", &options.key, b"7", MARKER]
        .iter()
        .map(|part| part.to_vec())
        .collect())
}

pub(super) fn validate(options: &Options, reply: &[u8], counter: &mut i64) -> io::Result<()> {
    let (steps, _, writes) =
        shape(&options.workload).ok_or_else(|| invalid("unknown identity workload"))?;
    let Frame::Array(values) = frame(reply)? else {
        return Err(mismatch("identity reply is not an array"));
    };
    let [Frame::Integer(checksum), native, Frame::Bulk(marker)] = values.as_slice() else {
        return Err(mismatch("identity reply shape differs"));
    };
    if *checksum != expected(steps) || *marker != MARKER {
        return Err(mismatch("identity checksum or binary argument differs"));
    }
    if writes {
        let next = counter
            .checked_add(1)
            .ok_or_else(|| mismatch("identity counter overflow"))?;
        if native != &Frame::Integer(next) {
            return Err(mismatch("identity real native INCR sequence differs"));
        }
        *counter = next;
    } else if native != &Frame::Bulk(b"0") {
        return Err(mismatch("identity native GET value differs"));
    }
    Ok(())
}

pub(super) fn proof(name: &str) -> Option<Value> {
    let (steps, readonly, writes) = shape(name)?;
    let source = source(name)?;
    Some(json!({
        "source_bytes": source.len(), "source_sha1": format!("{:x}", Sha1::digest(source.as_bytes())),
        "source_utf8": source, "semantic_steps": steps, "expected_checksum": expected(steps),
        "seed": 7, "marker_hex": "00ff0d0a7f8001fe00ff0d0a7f8001fe00ff0d0a7f8001fe00ff0d0a7f8001fe",
        "verb": if readonly { "EVALSHA_RO" } else { "EVALSHA" },
        "native_command": if writes { "INCR" } else { "GET" },
        "script_exists_before_cold": true,
        "timing_scope": "every public cached request includes engine preparation, fresh VM compilation, execution, native command and response; SCRIPT LOAD only establishes the cache hit before cold/warmup"
    }))
}
