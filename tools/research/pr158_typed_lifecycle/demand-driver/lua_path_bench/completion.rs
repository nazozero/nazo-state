//! Public two-connection interference measurement. No product instrumentation.
use super::*;
use std::sync::{
    Arc, Barrier,
    atomic::{AtomicUsize, Ordering},
};

const SOURCE: &[u8] = b"local s=0;for i=1,256 do s=s+i end;return {s,redis.call('INCR',KEYS[1])}";
const SUM: i64 = 32896;

pub(super) fn snapshot(
    target: u32,
    driver: u32,
    target_clock: Option<&ProcessClock>,
    driver_clock: Option<&ProcessClock>,
) -> io::Result<Value> {
    Ok(
        json!({"target_memory": memory(target)?, "driver_memory": memory(driver)?,
        "target_process_cpu_ns": cpu(target_clock)?, "driver_process_cpu_ns": cpu(driver_clock)?}),
    )
}

fn protocol(tcp: &mut Tcp, version: u8) -> io::Result<()> {
    if version == 2 {
        return Ok(());
    }
    tcp.version = RespVersion::Resp3;
    let reply = tcp.request(&wire(&[b"HELLO", b"3"])?)?;
    let Some((Frame::Map(values), used)) =
        resp_codec::decode(&reply, RespVersion::Resp3, Limits::default()).map_err(mismatch)?
    else {
        return Err(mismatch("HELLO3 did not produce map"));
    };
    if used != reply.len()
        || !values
            .iter()
            .any(|(key, value)| matches!((key, value), (Frame::Bulk(b"proto"), Frame::Integer(3))))
    {
        return Err(mismatch("HELLO3 protocol differs"));
    }
    Ok(())
}

fn validate_lua(reply: &[u8], expected: i64) -> io::Result<()> {
    match frame(reply)? {
        Frame::Array(values)
            if values.len() == 2
                && matches!(&values[0], Frame::Integer(SUM))
                && matches!(&values[1], Frame::Integer(value) if *value == expected) =>
        {
            Ok(())
        }
        other => Err(mismatch(format!("Lua concurrent reply differs: {other:?}"))),
    }
}

struct LaneReport {
    samples: Vec<u64>,
    active_seconds: f64,
    started_ns: u64,
    finished_ns: u64,
    warmup: usize,
    lua: bool,
    counter: i64,
}
struct LaneGuard {
    enough: Arc<AtomicUsize>,
    success: bool,
}
impl Drop for LaneGuard {
    fn drop(&mut self) {
        if !self.success {
            self.enough.fetch_or(4, Ordering::Release);
        }
    }
}

struct LaneContext {
    start: Instant,
    options: Options,
    barrier: Arc<Barrier>,
    enough: Arc<AtomicUsize>,
}

fn lane(
    mut tcp: Tcp,
    encoded: Vec<u8>,
    lua: bool,
    counter: i64,
    context: LaneContext,
) -> io::Result<(Tcp, LaneReport, i64)> {
    let LaneContext {
        start,
        options,
        barrier,
        enough,
    } = context;
    let bit = if lua { 2 } else { 1 };
    let mut guard = LaneGuard {
        enough: enough.clone(),
        success: false,
    };
    let mut counter = counter;
    let mut samples = Vec::with_capacity(options.min_samples.clamp(4096, 1_000_000));
    barrier.wait();
    let active_started = Instant::now();
    loop {
        let began = Instant::now();
        let reply = tcp.request(&encoded)?;
        let ns = began.elapsed().as_nanos() as u64;
        if lua {
            counter += 1;
            validate_lua(&reply, counter)?;
        } else {
            expect_bulk(&reply, GET_VALUE)?;
        }
        samples.push(ns);
        if samples.len() == options.min_samples {
            enough.fetch_or(bit, Ordering::Release);
        }
        let ready = enough.load(Ordering::Acquire);
        if ready & 4 != 0 {
            return Err(mismatch("peer lane failed"));
        }
        if start.elapsed() >= options.seconds && ready == 3 {
            break;
        }
    }
    let active_seconds = active_started.elapsed().as_secs_f64();
    let finish_since_shared_start_ns = start.elapsed().as_nanos() as u64;
    guard.success = true;
    Ok((
        tcp,
        LaneReport {
            samples,
            active_seconds,
            started_ns: active_started.duration_since(start).as_nanos() as u64,
            finished_ns: finish_since_shared_start_ns,
            warmup: options.warmup_samples,
            lua,
            counter,
        },
        counter,
    ))
}

fn histogram(lane: LaneReport) -> io::Result<Value> {
    let LaneReport {
        mut samples,
        active_seconds,
        started_ns,
        finished_ns,
        warmup,
        lua,
        counter,
    } = lane;
    let count = samples.len();
    let capacity = samples.capacity() * std::mem::size_of::<u64>();
    let mut report = json!({"samples":count,"active_seconds":active_seconds,
        "start_after_shared_start_ns":started_ns,"finish_since_shared_start_ns":finished_ns,
        "commands_per_second":count as f64 / active_seconds,
        "latency_sample_capacity_bytes":capacity,"validated_commands":count,"all_replies_verified":true,
        "cold_and_warmup_counter":if lua { 1 + warmup } else { 0 },
        "final_counter":if lua { Some(counter) } else { None }});
    if samples.is_empty() {
        return Err(mismatch("empty lane"));
    }
    samples.sort_unstable();
    let count = samples.len();
    let histogram: Vec<[u64; 2]> = samples
        .chunk_by(|a, b| a == b)
        .map(|x| [x[0], x.len() as u64])
        .collect();
    report["p50_us"] = json!(samples[(count * 50).div_ceil(100) - 1] as f64 / 1000.0);
    report["p99_us"] = json!(samples[(count * 99).div_ceil(100) - 1] as f64 / 1000.0);
    report["max_us"] = json!(samples[count - 1] as f64 / 1000.0);
    report["latency_histogram_ns_count"] = json!(histogram);
    report["p99_sample_count_gate"] = json!(count >= 10000);
    report["p99_report_min_samples"] = json!(10000);
    Ok(report)
}

pub(super) fn run(options: &Options) -> io::Result<Value> {
    let target = options.pid.unwrap();
    let driver = std::process::id();
    let target_identity = process_start(target)?;
    let target_clock = ProcessClock::for_pid(target)?;
    let driver_clock = ProcessClock::for_pid(driver)?;
    let before_prepare = snapshot(target, driver, target_clock.as_ref(), driver_clock.as_ref())?;
    let prepare_started = Instant::now();
    let mut ordinary = Tcp::connect(options)?;
    let mut lua = Tcp::connect(options)?;
    protocol(&mut ordinary, options.resp)?;
    protocol(&mut lua, options.resp)?;
    let mut lua_key = options.key.clone();
    lua_key.extend_from_slice(b":lua");
    expect_bytes(
        &ordinary.request(&wire(&[b"SET", &options.key, GET_VALUE])?)?,
        b"+OK\r\n",
    )?;
    expect_bytes(&lua.request(&wire(&[b"SET", &lua_key, b"0"])?)?, b"+OK\r\n")?;
    let get = wire(&[b"GET", &options.key])?;
    let eval = wire(&[b"EVAL", SOURCE, b"1", &lua_key])?;
    let prepare_ns = prepare_started.elapsed().as_nanos() as u64;
    let after_prepare = snapshot(target, driver, target_clock.as_ref(), driver_clock.as_ref())?;
    let cold = Instant::now();
    expect_bulk(&ordinary.request(&get)?, GET_VALUE)?;
    let ordinary_cold_ns = cold.elapsed().as_nanos() as u64;
    let cold = Instant::now();
    validate_lua(&lua.request(&eval)?, 1)?;
    let lua_cold_ns = cold.elapsed().as_nanos() as u64;
    let after_cold = snapshot(target, driver, target_clock.as_ref(), driver_clock.as_ref())?;
    let warmup = Instant::now();
    for index in 0..options.warmup_samples {
        expect_bulk(&ordinary.request(&get)?, GET_VALUE)?;
        validate_lua(&lua.request(&eval)?, index as i64 + 2)?;
    }
    let warmup_ns = warmup.elapsed().as_nanos() as u64;
    let barrier = Arc::new(Barrier::new(3));
    let enough = Arc::new(AtomicUsize::new(0));
    // Shared start includes both driver thread creations and barrier release.
    let before = snapshot(target, driver, target_clock.as_ref(), driver_clock.as_ref())?;
    let target_before = cpu(target_clock.as_ref())?.ok_or_else(|| mismatch("no target CPU"))?;
    let driver_before = cpu(driver_clock.as_ref())?.ok_or_else(|| mismatch("no driver CPU"))?;
    let start = Instant::now();
    let ordinary_thread = {
        let b = barrier.clone();
        let e = enough.clone();
        let o = options.clone();
        std::thread::spawn(move || {
            lane(
                ordinary,
                get,
                false,
                0,
                LaneContext {
                    start,
                    options: o,
                    barrier: b,
                    enough: e,
                },
            )
        })
    };
    let lua_thread = {
        let b = barrier.clone();
        let e = enough.clone();
        let o = options.clone();
        let initial = 1 + options.warmup_samples as i64;
        std::thread::spawn(move || {
            lane(
                lua,
                eval,
                true,
                initial,
                LaneContext {
                    start,
                    options: o,
                    barrier: b,
                    enough: e,
                },
            )
        })
    };
    barrier.wait();
    // Join both launched lanes before propagating a panic. LaneGuard signals
    // a peer failure during a released measurement loop. Thread-spawn/setup
    // failures remain process failures handled by the external runner.
    let ordinary_join = ordinary_thread.join();
    let lua_join = lua_thread.join();
    let ordinary_done = ordinary_join.map_err(|_| mismatch("ordinary lane panicked"))?;
    let lua_done = lua_join.map_err(|_| mismatch("Lua lane panicked"))?;
    let elapsed_ns = start.elapsed().as_nanos() as u64;
    let target_after = cpu(target_clock.as_ref())?.ok_or_else(|| mismatch("no target CPU"))?;
    let driver_after = cpu(driver_clock.as_ref())?.ok_or_else(|| mismatch("no driver CPU"))?;
    let after = snapshot(target, driver, target_clock.as_ref(), driver_clock.as_ref())?;
    let (mut ordinary, ordinary_report, _) = ordinary_done?;
    let (mut lua, lua_report, counter) = lua_done?;
    if process_start(target)? != target_identity {
        return Err(mismatch("server PID reused"));
    }
    expect_bulk(
        &ordinary.request(&wire(&[b"GET", &options.key])?)?,
        GET_VALUE,
    )?;
    expect_bulk(
        &lua.request(&wire(&[b"GET", &lua_key])?)?,
        counter.to_string().as_bytes(),
    )?;
    let close = Instant::now();
    expect_bytes(&ordinary.request(&wire(&[b"QUIT"])?)?, b"+OK\r\n")?;
    expect_bytes(&lua.request(&wire(&[b"QUIT"])?)?, b"+OK\r\n")?;
    drop(ordinary);
    drop(lua);
    let close_ns = close.elapsed().as_nanos() as u64;
    let after_close = snapshot(target, driver, target_clock.as_ref(), driver_clock.as_ref())?;
    // Histograms are constructed only after both lanes, all CPU/memory clocks,
    // terminal values and public connection closure have been observed.
    let ordinary_report = histogram(ordinary_report)?;
    let lua_report = histogram(lua_report)?;
    let total =
        ordinary_report["samples"].as_u64().unwrap() + lua_report["samples"].as_u64().unwrap();
    let server_cpu = target_after
        .checked_sub(target_before)
        .ok_or_else(|| mismatch("target CPU reversed"))?;
    let driver_cpu = driver_after
        .checked_sub(driver_before)
        .ok_or_else(|| mismatch("driver CPU reversed"))?;
    Ok(
        json!({"schema":"pr158.lua-completion-interference.v1","status":"ok",
        "path":"tcp","mode":options.mode,"mode_source":"runner verified owned server arguments",
        "workload":"get_with_lua","protocol":format!("RESP{}",options.resp),"label":options.label,
        "driver_pid":driver,"target_pid":target,"target_start_ticks":target_identity,
        "tcp_pid_verified_by_info":true,"connections":2,"pipeline":1,
        "lua_source_utf8":std::str::from_utf8(SOURCE).unwrap(),"lua_source_sha1":format!("{:x}",Sha1::digest(SOURCE)),
        "lua_expected_sum":SUM,"ordinary_value_hex":GET_VALUE.iter().map(|b|format!("{b:02x}")).collect::<String>(),
        "prepare_ns":prepare_ns,"warmup_ns":warmup_ns,"warmup_samples_per_lane":options.warmup_samples,
        "cold_samples_per_lane":1,"ordinary_cold_ns":ordinary_cold_ns,"lua_cold_ns":lua_cold_ns,
        "requested_seconds":options.seconds.as_secs_f64(),"requested_min_samples_per_lane":options.min_samples,
        "shared_elapsed_ns":elapsed_ns,"total_completed_commands":total,
        "server_cpu_ns":server_cpu,"driver_total_cpu_ns":driver_cpu,
        "process_cpu_samples_ns":{"target_before":target_before,"target_after":target_after,
            "driver_before":driver_before,"driver_after":driver_after},
        "server_cpu_ns_per_total_op":server_cpu as f64 / total as f64,
        "driver_cpu_ns_per_total_op":driver_cpu as f64 / total as f64,
        "total_cpu_ns_per_total_op":(server_cpu+driver_cpu) as f64 / total as f64,
        "cpu_scope":"server total and entire two-thread driver process; neither split between lanes; denominator is all acknowledged measured GET+EVAL operations",
        "ordinary":ordinary_report,"lua":lua_report,"final_state_verified":true,"lua_final_value":counter,
        "ordinary_final_value_verified":true,"lua_final_value_verified":true,
        "connection_close_ns":close_ns,"quit_replies_verified":true,
        "lifecycle":{"before_prepare":before_prepare,"after_prepare":after_prepare,"after_cold":after_cold,
            "before_measure":before,"after_measure":after,"after_close":after_close},
        "measurement_scope":"both lane loops finish before CPU/memory samples and histogram work; driver thread spawn/join included in shared window; all replies validated; no internal pending count inferred"}),
    )
}
