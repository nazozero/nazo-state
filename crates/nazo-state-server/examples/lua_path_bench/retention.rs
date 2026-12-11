//! Public, one-call-per-library idle process observation; no private VM access.
use super::*;

const LIBRARIES: usize = 16;
const PAYLOAD_BYTES: usize = 256 * 1024;
const OFFSETS_MS: [u64; 3] = [0, 100, 500];

fn field<'a, 'b>(value: &'a Frame<'b>, key: &[u8]) -> io::Result<&'a Frame<'b>> {
    let Frame::Array(fields) = value else {
        return Err(mismatch("expected RESP2 key/value array"));
    };
    if !fields.len().is_multiple_of(2) {
        return Err(mismatch("odd key/value field count"));
    }
    let mut found = None;
    for pair in fields.as_chunks::<2>().0 {
        let Frame::Bulk(name) = pair[0] else {
            return Err(mismatch("field name is not a bulk string"));
        };
        if name == key && found.replace(&pair[1]).is_some() {
            return Err(mismatch("duplicate response field"));
        }
    }
    found.ok_or_else(|| mismatch("missing response field"))
}

fn library_name(index: usize) -> String {
    format!("pr158_d_retained_library_{index:02}")
}

fn function_name(index: usize) -> String {
    format!("pr158_d_retained_function_{index:02}")
}

fn verify_roster(reply: &[u8]) -> io::Result<()> {
    let Frame::Array(libraries) = frame(reply)? else {
        return Err(mismatch("FUNCTION LIST is not an array"));
    };
    if libraries.len() != LIBRARIES {
        return Err(mismatch("FUNCTION LIST library count differs"));
    }
    let mut observed = BTreeMap::new();
    for library in &libraries {
        let (Frame::Bulk(name), Frame::Bulk(b"LUA"), Frame::Array(functions)) = (
            field(library, b"library_name")?,
            field(library, b"engine")?,
            field(library, b"functions")?,
        ) else {
            return Err(mismatch("FUNCTION LIST fields differ"));
        };
        let [function] = functions.as_slice() else {
            return Err(mismatch("expected exactly one function per library"));
        };
        let Frame::Bulk(function) = field(function, b"name")? else {
            return Err(mismatch("function name is not a bulk string"));
        };
        if observed.insert(name.to_vec(), function.to_vec()).is_some() {
            return Err(mismatch("duplicate library in FUNCTION LIST"));
        }
    }
    for index in 0..LIBRARIES {
        if observed
            .get(library_name(index).as_bytes())
            .map(Vec::as_slice)
            != Some(function_name(index).as_bytes())
        {
            return Err(mismatch("FUNCTION LIST name inventory differs"));
        }
    }
    Ok(())
}

fn verify_stats(reply: &[u8]) -> io::Result<()> {
    let stats = frame(reply)?;
    if !matches!(field(&stats, b"running_script")?, Frame::NullBulk) {
        return Err(mismatch("a function remains active after its reply"));
    }
    let lua = field(field(&stats, b"engines")?, b"LUA")?;
    for key in [b"libraries_count".as_slice(), b"functions_count".as_slice()] {
        if !matches!(field(lua, key)?, Frame::Integer(value) if *value == LIBRARIES as i64) {
            return Err(mismatch("FUNCTION STATS live roster count differs"));
        }
    }
    Ok(())
}

fn verify_public_state(
    request: &mut impl FnMut(&[&[u8]], &[u8]) -> RequestResult,
) -> io::Result<Value> {
    let list = command(request, &[b"FUNCTION", b"LIST"])?;
    verify_roster(&list)?;
    let stats = command(request, &[b"FUNCTION", b"STATS"])?;
    verify_stats(&stats)?;
    Ok(json!({
        "verified": true,
        "libraries": LIBRARIES,
        "functions": LIBRARIES,
        "running_function": false,
        "list_resp2": std::str::from_utf8(&list).map_err(mismatch)?,
        "stats_resp2": std::str::from_utf8(&stats).map_err(mismatch)?
    }))
}

fn raw_memory(pid: u32) -> io::Result<Value> {
    let path = format!("/proc/{pid}/smaps_rollup");
    let raw = std::fs::read_to_string(&path)?;
    let field = |name: &str| -> io::Result<u64> {
        let mut rows = raw.lines().filter_map(|line| line.strip_prefix(name));
        let line = rows.next().ok_or_else(|| mismatch("missing smaps field"))?;
        if rows.next().is_some() {
            return Err(mismatch("duplicate smaps field"));
        }
        let mut parts = line.split_whitespace();
        let value = parts
            .next()
            .ok_or_else(|| mismatch("missing smaps quantity"))?
            .parse::<u64>()
            .map_err(mismatch)?;
        if parts.next() != Some("kB") || parts.next().is_some() || value == 0 {
            return Err(mismatch("invalid smaps quantity or units"));
        }
        Ok(value)
    };
    Ok(
        json!({"pid": pid, "source": path, "rss_kib": field("Rss:")?,
        "pss_kib": field("Pss:")?, "raw": raw}),
    )
}

pub(super) fn observe(
    options: &Options,
    mut request: impl FnMut(&[&[u8]], &[u8]) -> RequestResult,
) -> io::Result<Value> {
    if options.mode != "memory"
        || options.catalog_state != "as-is"
        || options.embedded_api != "command"
    {
        return Err(invalid(
            "idle retention requires Memory, no catalog prime and command API",
        ));
    }
    let driver_pid = std::process::id();
    let target_pid = if options.path == "tcp" {
        options.pid.unwrap()
    } else {
        driver_pid
    };
    let target_identity = process_start(target_pid)?;
    for index in 0..LIBRARIES {
        let name = library_name(index);
        let function = function_name(index);
        let source = format!(
            "#!lua name={name}\nredis.register_function{{function_name='{function}',flags={{'no-writes'}},callback=function(keys,args) if #keys~=0 or #args~=1 then error('retention arity') end;return {{#args[1],redis.sha1hex(args[1])}} end}}"
        );
        expect_bulk(
            &command(&mut request, &[b"FUNCTION", b"LOAD", source.as_bytes()])?,
            name.as_bytes(),
        )?;
    }
    let before_fill = verify_public_state(&mut request)?;
    let mut calls = Vec::with_capacity(LIBRARIES);
    for index in 0..LIBRARIES {
        let payload: Vec<u8> = (0..PAYLOAD_BYTES)
            .map(|offset| (offset * 73 + index * 17 + 19) as u8)
            .collect();
        let expected = format!("{:x}", Sha1::digest(&payload));
        let function = function_name(index);
        let args: [&[u8]; 4] = [b"FCALL", function.as_bytes(), b"0", &payload];
        let encoded = wire(&args)?;
        let started = Instant::now();
        let reply = request(&args, &encoded)?;
        let elapsed_ns = started.elapsed().as_nanos();
        if !matches!(frame(&reply)?, Frame::Array(values)
            if matches!(values.as_slice(), [Frame::Integer(length), Frame::Bulk(digest)]
                if *length == PAYLOAD_BYTES as i64 && *digest == expected.as_bytes()))
        {
            return Err(mismatch(
                "retention FCALL length or full input digest differs",
            ));
        }
        calls.push(
            json!({"library_index": index, "library": library_name(index),
            "function": function, "payload_bytes": PAYLOAD_BYTES, "payload_sha1": expected,
            "reply_resp2": std::str::from_utf8(&reply).map_err(mismatch)?,
            "reply_verified": true, "call_elapsed_ns": elapsed_ns}),
        );
        // The input, wire and reply Vecs end this iteration. Library VMs and
        // their actual remaining memory stay alive; no forced GC or trimming.
    }
    let idle_started = Instant::now();
    let mut snapshots = Vec::with_capacity(OFFSETS_MS.len());
    for scheduled_ms in OFFSETS_MS {
        let deadline = Duration::from_millis(scheduled_ms);
        if let Some(remaining) = deadline.checked_sub(idle_started.elapsed()) {
            std::thread::sleep(remaining);
        }
        let capture_started_ns = idle_started.elapsed().as_nanos();
        let target = raw_memory(target_pid)?;
        let driver = if target_pid == driver_pid {
            target.clone()
        } else {
            raw_memory(driver_pid)?
        };
        let capture_finished_ns = idle_started.elapsed().as_nanos();
        snapshots.push(json!({"scheduled_offset_ms": scheduled_ms,
            "capture_started_ns": capture_started_ns, "capture_finished_ns": capture_finished_ns,
            "target": target, "driver": driver}));
    }
    if process_start(target_pid)? != target_identity {
        return Err(mismatch("target PID changed during retention observation"));
    }
    let after_idle = verify_public_state(&mut request)?;
    Ok(json!({
        "schema": "pr158.lua-retention-idle.v1", "status": "ok", "label": options.label,
        "path": options.path, "mode": options.mode, "workload": options.workload,
        "catalog_state": "as-is", "protocol": "RESP2", "connections": 1, "pipeline": 1,
        "embedded_api": if options.path == "embedded" { Some("command") } else { None },
        "shards": if options.path == "embedded" { Some(options.shards) } else { None },
        "target_pid": target_pid, "driver_pid": driver_pid, "target_start_ticks": target_identity,
        "tcp_pid_verified_by_info": options.path == "tcp", "libraries": LIBRARIES,
        "calls_per_library": 1, "payload_bytes_per_library": PAYLOAD_BYTES,
        "payload_pattern": "byte[i] = (i * 73 + library_index * 17 + 19) mod 256",
        "all_replies_verified": true, "calls": calls, "before_fill": before_fill,
        "snapshots": snapshots, "after_idle": after_idle, "final_state_verified": true,
        "scope": "sixteen calls only; no stable P99 or throughput claim; raw whole-process idle RSS/PSS; no baseline subtraction, forced GC, trimming, function calls or native commands during snapshots",
        "state_scope": "library VMs remain alive; this observation does not prove release of all Lua payloads, string-pool entries, stack capacity or allocator memory",
        "driver_version": env!("CARGO_PKG_VERSION"), "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH
    }))
}
