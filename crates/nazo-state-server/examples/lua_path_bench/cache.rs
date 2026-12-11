//! Public-command cache study. This module never imports the private cache.
//!
//! All script executions update one ordinary native key and validate id, nonce,
//! and the acknowledged counter. Preparation, history, close and normal reopen
//! remain visible costs. Latency records are materialized after each phase;
//! this work is charged to the complete driver lifecycle, not its command timer.

use super::*;
use std::mem::size_of;

const CACHE_SCHEMA: &str = "pr158.lua-cache-bench.v1";
const SEED: u64 = 15806;
const MISSING: &[u8] = b"ffffffffffffffffffffffffffffffffffffffff";

pub(super) fn recognized(workload: &str) -> bool {
    matches!(
        workload,
        "cache_get"
            | "cache_get_catalog"
            | "cache_pinned4"
            | "cache_pinned3584"
            | "cache_pinned3585"
            | "cache_mixed"
            | "cache_hot"
            | "cache_round_robin"
            | "cache_skew"
            | "cache_probe"
            | "cache_unique"
            | "cache_history"
            | "cache_reopen"
    )
}

#[derive(Clone, Copy)]
enum Kind {
    Set,
    Get,
    Load,
    Eval,
    EvalSha,
    Miss,
    ExistsHit,
    ExistsMiss,
    Flush,
    Catalog,
    CatalogCount,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Set => "set",
            Self::Get => "get",
            Self::Load => "script_load",
            Self::Eval => "eval",
            Self::EvalSha => "evalsha",
            Self::Miss => "evalsha_miss",
            Self::ExistsHit => "exists_hit",
            Self::ExistsMiss => "exists_miss",
            Self::Flush => "flush",
            Self::Catalog => "command",
            Self::CatalogCount => "command_count",
        }
    }

    fn executes_lua(self) -> bool {
        matches!(self, Self::Eval | Self::EvalSha)
    }
}

struct Sample {
    kind: Kind,
    ns: u64,
}

#[derive(Default)]
struct Samples(Vec<Sample>);

struct Metrics {
    driver_pid: u32,
    server_pid: Option<u32>,
    driver_clock: Option<ProcessClock>,
    server_clock: Option<ProcessClock>,
}

struct Reading {
    at: Instant,
    driver_cpu: Option<u64>,
    server_cpu: Option<u64>,
    memory: Value,
}

impl Metrics {
    fn new(options: &Options) -> io::Result<Self> {
        let driver_pid = std::process::id();
        let server_pid = (options.path == "tcp").then(|| options.pid.unwrap());
        if server_pid == Some(driver_pid) {
            return Err(invalid("server and driver must be different processes"));
        }
        Ok(Self {
            driver_pid,
            server_pid,
            driver_clock: ProcessClock::for_pid(driver_pid)?,
            server_clock: server_pid.map(ProcessClock::for_pid).transpose()?.flatten(),
        })
    }

    fn memory(&self) -> io::Result<Value> {
        Ok(json!({
            "driver": memory(self.driver_pid)?,
            "server": self.server_pid.map(memory).transpose()?,
        }))
    }

    fn begin(&self) -> io::Result<Reading> {
        let memory = self.memory()?;
        let driver_cpu = cpu(self.driver_clock.as_ref())?;
        let server_cpu = cpu(self.server_clock.as_ref())?;
        Ok(Reading {
            at: Instant::now(),
            driver_cpu,
            server_cpu,
            memory,
        })
    }

    fn finish(&self, before: Reading) -> io::Result<Value> {
        let wall_ns = u64::try_from(before.at.elapsed().as_nanos()).map_err(mismatch)?;
        let driver_after = cpu(self.driver_clock.as_ref())?;
        let server_after = cpu(self.server_clock.as_ref())?;
        let driver_ns = cpu_delta(before.driver_cpu, driver_after)?;
        let server_ns = cpu_delta(before.server_cpu, server_after)?;
        let total_ns = match (driver_ns, self.server_pid, server_ns) {
            (Some(driver), None, _) => Some(driver),
            (Some(driver), Some(_), Some(server)) => driver.checked_add(server),
            _ => None,
        };
        Ok(json!({
            "wall_ns": wall_ns,
            "cpu": {
                "driver_before_ns": before.driver_cpu,
                "driver_after_ns": driver_after,
                "driver_ns": driver_ns,
                "server_before_ns": before.server_cpu,
                "server_after_ns": server_after,
                "server_ns": server_ns,
                "total_ns": total_ns,
            },
            "memory_before": before.memory,
            "memory_after": self.memory()?,
        }))
    }

    fn observe<T>(
        &self,
        name: &str,
        capacity: usize,
        operation: impl FnOnce(&mut Samples) -> io::Result<T>,
    ) -> io::Result<(Value, T)> {
        let mut samples = Samples(Vec::with_capacity(capacity));
        let before = self.begin()?;
        let output = operation(&mut samples)?;
        Ok((self.phase_finished(name, before, samples)?, output))
    }

    fn phase_finished(&self, name: &str, before: Reading, samples: Samples) -> io::Result<Value> {
        let mut phase = self.finish(before)?;
        phase["name"] = json!(name);
        phase["commands"] = json!(samples.0.len());
        phase["successful_lua_commands"] = json!(
            samples
                .0
                .iter()
                .filter(|sample| sample.kind.executes_lua())
                .count()
        );
        phase["retained_samples_bytes"] = json!(samples.0.capacity() * size_of::<Sample>());
        let mut kinds: BTreeMap<&str, BTreeMap<u64, u64>> = BTreeMap::new();
        for sample in &samples.0 {
            *kinds
                .entry(sample.kind.name())
                .or_default()
                .entry(sample.ns)
                .or_default() += 1;
        }
        let mut objects = serde_json::Map::new();
        for (name, histogram) in kinds {
            let count: u64 = histogram.values().sum();
            objects.insert(
                name.into(),
                json!({
                    "samples": count,
                    "checked_replies": count,
                    "histogram_ns": histogram.into_iter().collect::<Vec<_>>(),
                }),
            );
        }
        phase["kinds"] = Value::Object(objects);
        // A killed/timed-out cell retains completed-phase receipts and the
        // periodic measured command counts. It never becomes a valid window.
        eprintln!(
            "{}",
            json!({
                "schema": "pr158.lua-cache-progress.v1",
                "phase": name,
                "commands": phase["commands"],
                "successful_lua_commands": phase["successful_lua_commands"],
                "wall_ns": phase["wall_ns"],
                "cpu": phase["cpu"],
                "memory_after": phase["memory_after"],
            })
        );
        Ok(phase)
    }
}

struct Script {
    id: u64,
    source: Vec<u8>,
    hash: Vec<u8>,
}

impl Script {
    fn new(id: u64) -> io::Result<Self> {
        let source =
            format!("local v=redis.call('INCR',KEYS[1]);return {{{id},ARGV[1],v}}").into_bytes();
        let hash = format!("{:x}", Sha1::digest(&source)).into_bytes();
        if hash.as_slice() == MISSING {
            return Err(mismatch("generated source collides with frozen miss key"));
        }
        Ok(Self { id, source, hash })
    }
}

struct State {
    scripts: Vec<Script>,
    tick: u64,
    random: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            scripts: Vec::new(),
            tick: 0,
            random: SEED,
        }
    }
}

struct Trial<'a, Q> {
    options: &'a Options,
    metrics: &'a Metrics,
    request: Q,
    phases: Vec<Value>,
    counter: u64,
    nonce: u64,
    ordinary: bool,
}

impl<Q: FnMut(&[&[u8]], &[u8]) -> RequestResult> Trial<'_, Q> {
    fn phase<T>(
        &mut self,
        name: &str,
        capacity: usize,
        operation: impl FnOnce(&mut Self, &mut Samples) -> io::Result<T>,
    ) -> io::Result<T> {
        let metrics = self.metrics;
        let (phase, output) =
            metrics.observe(name, capacity, |samples| operation(self, samples))?;
        self.phases.push(phase);
        Ok(output)
    }

    fn command<T>(
        &mut self,
        samples: &mut Samples,
        kind: Kind,
        args: &[&[u8]],
        validate: impl FnOnce(&[u8]) -> io::Result<T>,
    ) -> io::Result<T> {
        let encoded = wire(args)?;
        let started = Instant::now();
        let reply = (self.request)(args, &encoded)?;
        let ns = u64::try_from(started.elapsed().as_nanos()).map_err(mismatch)?;
        let output = validate(&reply)?;
        samples.0.push(Sample { kind, ns });
        Ok(output)
    }

    fn lua(&mut self, samples: &mut Samples, script: &Script, eval: bool) -> io::Result<()> {
        let next = self
            .counter
            .checked_add(1)
            .ok_or_else(|| mismatch("counter overflow"))?;
        let nonce = self
            .nonce
            .checked_add(1)
            .ok_or_else(|| mismatch("nonce overflow"))?;
        let nonce_bytes = nonce.to_string();
        let options = self.options;
        let (name, payload, kind): (&[u8], &[u8], Kind) = if eval {
            (b"EVAL", &script.source, Kind::Eval)
        } else {
            (b"EVALSHA", &script.hash, Kind::EvalSha)
        };
        self.command(
            samples,
            kind,
            &[name, payload, b"1", &options.key, nonce_bytes.as_bytes()],
            |reply| match frame(reply)? {
                Frame::Array(values)
                    if matches!(values.as_slice(),
                        [Frame::Integer(id), Frame::Bulk(actual), Frame::Integer(counter)]
                        if *id == script.id as i64 && *actual == nonce_bytes.as_bytes()
                            && *counter == next as i64) =>
                {
                    Ok(())
                }
                value => Err(mismatch(format!(
                    "script id/nonce/native counter mismatch: {value:?}"
                ))),
            },
        )?;
        self.counter = next;
        self.nonce = nonce;
        Ok(())
    }

    fn load(&mut self, samples: &mut Samples, script: &Script) -> io::Result<()> {
        self.command(
            samples,
            Kind::Load,
            &[b"SCRIPT", b"LOAD", &script.source],
            |reply| expect_bulk(reply, &script.hash),
        )
    }

    fn exists(&mut self, samples: &mut Samples, script: &Script, present: bool) -> io::Result<()> {
        let kind = if present {
            Kind::ExistsHit
        } else {
            Kind::ExistsMiss
        };
        self.command(
            samples,
            kind,
            &[b"SCRIPT", b"EXISTS", &script.hash],
            |reply| match frame(reply)? {
                Frame::Array(values)
                    if matches!(values.as_slice(), [Frame::Integer(value)]
                    if *value == i64::from(present)) =>
                {
                    Ok(())
                }
                value => Err(mismatch(format!("SCRIPT EXISTS mismatch: {value:?}"))),
            },
        )
    }

    fn miss(&mut self, samples: &mut Samples, hash: &[u8]) -> io::Result<()> {
        self.command(samples, Kind::Miss, &[b"EVALSHA", hash, b"0"], |reply| {
            expect_bytes(reply, b"-NOSCRIPT No matching script. Please use EVAL.\r\n")
        })
    }

    fn get(&mut self, samples: &mut Samples) -> io::Result<String> {
        let expected = if self.ordinary {
            GET_VALUE.to_vec()
        } else {
            self.counter.to_string().into_bytes()
        };
        let options = self.options;
        self.command(samples, Kind::Get, &[b"GET", &options.key], |reply| {
            expect_bulk(reply, &expected)?;
            let Frame::Bulk(actual) = frame(reply)? else {
                unreachable!()
            };
            Ok(std::str::from_utf8(actual).map_err(mismatch)?.to_owned())
        })
    }

    fn catalog(&mut self, samples: &mut Samples) -> io::Result<()> {
        self.command(samples, Kind::Catalog, &[b"COMMAND"], |reply| {
            let Frame::Array(rows) = frame(reply)? else {
                return Err(mismatch("full COMMAND was not an array"));
            };
            let mut entries = BTreeMap::new();
            catalog_entries(&rows, None, &mut entries)?;
            let mut inventory = Sha1::new();
            for (name, arity) in &entries {
                inventory.update(name.as_bytes());
                inventory.update(b"\0");
                inventory.update(arity.to_string().as_bytes());
                inventory.update(b"\n");
            }
            if rows.len() != 461
                || entries.len() != 693
                || format!("{:x}", inventory.finalize())
                    != "326c3a7eb5eadcc8f8d4844da85fd9f16af088f1"
            {
                return Err(mismatch("complete public COMMAND inventory changed"));
            }
            Ok(())
        })?;
        self.command(
            samples,
            Kind::CatalogCount,
            &[b"COMMAND", b"COUNT"],
            |reply| expect_integer(reply, 461),
        )
    }

    fn prepare(&mut self, state: &mut State) -> io::Result<()> {
        self.phase("setup", 1, |trial, samples| {
            let options = trial.options;
            let value = if trial.ordinary { GET_VALUE } else { b"0" };
            trial.command(
                samples,
                Kind::Set,
                &[b"SET", &options.key, value],
                |reply| expect_bytes(reply, b"+OK\r\n"),
            )
        })?;
        let workload = self.options.workload.as_str();
        if workload == "cache_get_catalog" {
            self.phase("catalog", 2, |trial, samples| trial.catalog(samples))?;
        }
        if self.ordinary || workload == "cache_unique" {
            return Ok(());
        }
        if workload == "cache_history" {
            for (name, first, last, pin) in [
                ("history_fill", 0, 500, false),
                ("history_pin", 0, 500, true),
                ("history_refill", 500, 1000, false),
                ("history_evict", 1000, 1500, false),
            ] {
                self.phase(name, 0, |trial, samples| {
                    for id in first..last {
                        let script = Script::new(id)?;
                        if pin {
                            trial.load(samples, &script)?;
                        } else {
                            trial.lua(samples, &script, true)?;
                        }
                    }
                    Ok(())
                })?;
            }
            self.phase("history_flush", 2, |trial, samples| {
                trial.command(
                    samples,
                    Kind::Flush,
                    &[b"SCRIPT", b"FLUSH", b"SYNC"],
                    |reply| expect_bytes(reply, b"+OK\r\n"),
                )?;
                let scripts = [Script::new(0)?, Script::new(1000)?, Script::new(1499)?];
                trial.command(
                    samples,
                    Kind::ExistsMiss,
                    &[
                        b"SCRIPT",
                        b"EXISTS",
                        &scripts[0].hash,
                        &scripts[1].hash,
                        &scripts[2].hash,
                    ],
                    |reply| match frame(reply)? {
                        Frame::Array(values)
                            if values.len() == 3
                                && values
                                    .iter()
                                    .all(|value| matches!(value, Frame::Integer(0))) =>
                        {
                            Ok(())
                        }
                        value => Err(mismatch(format!(
                            "flushed script hashes remain present: {value:?}"
                        ))),
                    },
                )
            })?;
            self.phase("history_idle", 0, |_, _| {
                std::thread::sleep(Duration::from_millis(500));
                Ok(())
            })?;
            return self.phase("history_reseed", 1, |trial, samples| {
                let script = Script::new(2000)?;
                trial.lua(samples, &script, true)?;
                state.scripts.push(script);
                Ok(())
            });
        }
        self.phase("preload", 0, |trial, samples| {
            let (count, pinned) = match trial.options.workload.as_str() {
                "cache_pinned4" => (4, 4),
                "cache_pinned3584" => (3584, 3584),
                "cache_pinned3585" => (3585, 3585),
                "cache_mixed" => (628, 128),
                _ => (500, 0),
            };
            for id in 0..count {
                let script = Script::new(id)?;
                if id < pinned {
                    trial.load(samples, &script)?;
                } else {
                    trial.lua(samples, &script, true)?;
                }
                state.scripts.push(script);
            }
            Ok(())
        })
    }

    fn step(&mut self, samples: &mut Samples, state: &mut State) -> io::Result<()> {
        let tick = state.tick;
        match self.options.workload.as_str() {
            "cache_get" | "cache_get_catalog" => {
                self.get(samples)?;
            }
            "cache_unique" => self.lua(samples, &Script::new(tick)?, true)?,
            "cache_probe" => {
                let cycle = tick / 6;
                match tick % 6 {
                    0 => self.lua(samples, &Script::new(499 + cycle)?, false)?,
                    1 => self.exists(samples, &Script::new(cycle)?, true)?,
                    2 => self.miss(samples, MISSING)?,
                    3 => self.lua(samples, &Script::new(500 + cycle)?, true)?,
                    4 => self.exists(samples, &Script::new(cycle)?, false)?,
                    5 => self.miss(samples, &Script::new(cycle)?.hash)?,
                    _ => unreachable!(),
                }
            }
            workload => {
                let index = match workload {
                    "cache_hot" | "cache_history" => 0,
                    "cache_mixed" => {
                        let cycle = tick / 4;
                        match tick % 4 {
                            0 => cycle % 128,
                            1 => 128 + cycle % 500,
                            2 => (cycle + 64) % 128,
                            3 => 128 + (73 * cycle + 250) % 500,
                            _ => unreachable!(),
                        }
                    }
                    "cache_skew" => {
                        state.random ^= state.random << 13;
                        state.random ^= state.random >> 7;
                        state.random ^= state.random << 17;
                        let value = state.random;
                        if value % 10 < 8 {
                            (value / 10) % 10
                        } else {
                            10 + (value / 10) % 490
                        }
                    }
                    _ => tick % state.scripts.len() as u64,
                } as usize;
                self.lua(samples, &state.scripts[index], false)?;
            }
        }
        state.tick += 1;
        Ok(())
    }

    fn measure(mut self) -> io::Result<Value> {
        let mut state = State::default();
        self.prepare(&mut state)?;
        self.phase("cold", 1, |trial, samples| trial.step(samples, &mut state))?;
        self.phase("warmup", self.options.warmup_samples, |trial, samples| {
            for _ in 0..trial.options.warmup_samples {
                trial.step(samples, &mut state)?;
            }
            Ok(())
        })?;
        self.phase("measure", self.options.min_samples, |trial, samples| {
            let start = Instant::now();
            while samples.0.len() < trial.options.min_samples
                || start.elapsed() < trial.options.seconds
            {
                trial.step(samples, &mut state)?;
                if samples.0.len() % 1024 == 0 {
                    eprintln!(
                        "{}",
                        json!({
                            "schema": "pr158.lua-cache-progress.v1", "phase": "measure_partial",
                            "commands": samples.0.len(), "elapsed_ns": start.elapsed().as_nanos(),
                            "acknowledged_counter": trial.counter,
                        })
                    );
                }
            }
            Ok(())
        })?;
        let final_value = self.phase("verify", 1, |trial, samples| trial.get(samples))?;
        let fixture_bytes: usize = state
            .scripts
            .iter()
            .map(|script| script.source.capacity() + script.hash.capacity())
            .sum::<usize>()
            + state.scripts.capacity() * size_of::<Script>();
        Ok(json!({
            "schema": CACHE_SCHEMA, "status": "ok", "path": self.options.path,
            "mode": self.options.mode, "workload": self.options.workload,
            "protocol": "RESP2", "resp": 2,
            "requested_seconds": self.options.seconds.as_secs_f64(),
            "requested_min_commands": self.options.min_samples,
            "warmup_commands": self.options.warmup_samples, "cold_commands": 1, "seed": SEED,
            "pids": {"driver": self.metrics.driver_pid, "server": self.metrics.server_pid},
            "expected_counter": if self.ordinary { None } else { Some(self.counter) },
            "final_nonce": if self.ordinary { None } else { Some(self.nonce) },
            "final_value": final_value, "all_replies_verified": true,
            "catalog_verified": self.options.workload == "cache_get_catalog",
            "phases": self.phases, "script_fixture_capacity_bytes": fixture_bytes,
            "native_final_value_verified": false, "reopen_verified": false,
            "connection_info_commands": usize::from(self.options.path == "tcp"),
            "scope": "public commands only; no private cache observation, forced GC or trim; each successful Lua request increments the same native key; all setup/cold/history costs retained",
            "latency_scope": "wire encoding and response validation outside request latency, inside phase wall/CPU; full histograms after phase clocks; sample storage and progress logs charged; embedded CPU/RSS include driver",
            "observation_cost_scope": "phase sample-Vec preallocation and histogram materialization are outside phase clocks and inside whole-driver lifecycle; Embedded hot RSS/PSS includes variable sample capacity and cannot alone identify cache occupancy; inspect open/preload/history and retained_samples_bytes; TCP separates server and driver",
        }))
    }
}

enum Store {
    Memory(ByteStore),
    Write(PersistentStore<false>),
    Sync(PersistentStore<true>),
}

impl Store {
    fn open(options: &Options, directory: Option<&Directory>) -> io::Result<Self> {
        Ok(match options.mode.as_str() {
            "memory" => Self::Memory(ByteStore::new(options.shards)),
            "write" => Self::Write(PersistentStore::open_with_shards(
                &directory.unwrap().0,
                options.shards,
            )?),
            "sync" => Self::Sync(PersistentStore::open_with_shards(
                &directory.unwrap().0,
                options.shards,
            )?),
            _ => return Err(invalid("unknown storage mode")),
        })
    }

    fn runtime(&self) -> EmbeddedCommands<'_> {
        match self {
            Self::Memory(store) => EmbeddedCommands::memory(store),
            Self::Write(store) => EmbeddedCommands::write(store),
            Self::Sync(store) => EmbeddedCommands::sync(store),
        }
    }

    fn verify(&self, options: &Options, expected: &str) -> io::Result<()> {
        let actual = DatabaseId(0).with_key(&options.key, |key| match self {
            Self::Memory(store) => Ok(store.read(key, |value| value.map(<[u8]>::to_vec))),
            Self::Write(store) => store.read(key, |value| value.map(<[u8]>::to_vec)),
            Self::Sync(store) => store.read(key, |value| value.map(<[u8]>::to_vec)),
        })?;
        if actual.as_deref() != Some(expected.as_bytes()) {
            return Err(mismatch(
                "direct native value differs from verified public GET",
            ));
        }
        Ok(())
    }
}

fn append(report: &mut Value, phase: Value) -> io::Result<()> {
    report["phases"]
        .as_array_mut()
        .ok_or_else(|| mismatch("missing phase ledger"))?
        .push(phase);
    Ok(())
}

fn reopen_tcp(options: &Options) -> io::Result<Value> {
    if options.path != "tcp" || !matches!(options.mode.as_str(), "write" | "sync") {
        return Err(invalid("cache_reopen requires TCP durable mode"));
    }
    let expected = options
        .cache_expected_counter
        .ok_or_else(|| invalid("missing acknowledged counter for reopen"))?;
    let mut tcp = Tcp::connect(options)?;
    let reply = tcp.request(&wire(&[b"GET", &options.key])?)?;
    expect_bulk(&reply, expected.to_string().as_bytes())?;
    Ok(
        json!({"schema": "pr158.lua-cache-reopen.v1", "status": "ok",
        "mode": options.mode, "path": options.path, "expected_counter": expected,
        "observed_counter": std::str::from_utf8(match frame(&reply)? {
            Frame::Bulk(value) => value, _ => unreachable!(),
        }).map_err(mismatch)?.parse::<u64>().map_err(mismatch)?,
        "public_get_verified": true, "connection_info_commands": 1,
        "reply_hex": reply.iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
        "scope": "normal server shutdown and native-store reopen; no crash or power-loss inference"}),
    )
}

pub(super) fn run(options: &Options) -> io::Result<Value> {
    if options.workload == "cache_reopen" {
        return reopen_tcp(options);
    }
    if options.resp != 2 || options.embedded_api != "command" || options.catalog_state != "as-is" {
        return Err(invalid(
            "cache study fixes RESP2, embedded command API and explicit catalog workload",
        ));
    }
    let metrics = Metrics::new(options)?;
    let lifecycle = metrics.begin()?;
    let ordinary = matches!(options.workload.as_str(), "cache_get" | "cache_get_catalog");
    let mut report;
    if options.path == "tcp" {
        let (open, mut tcp) = metrics.observe("open", 0, |_| Tcp::connect(options))?;
        report = Trial {
            options,
            metrics: &metrics,
            request: |_: &[&[u8]], encoded: &[u8]| tcp.request(encoded),
            phases: vec![open],
            counter: 0,
            nonce: 0,
            ordinary,
        }
        .measure()?;
        append(
            &mut report,
            metrics
                .observe("close", 0, |_| {
                    drop(tcp);
                    Ok(())
                })?
                .0,
        )?;
    } else {
        let opening = metrics.begin()?;
        let directory = if options.mode == "memory" {
            None
        } else {
            Some(Directory::new(&options.data_root)?)
        };
        let store = Store::open(options, directory.as_ref())?;
        let runtime = store.runtime();
        let mut connection = runtime.connect(RespVersion::Resp2);
        let open = metrics.phase_finished("open", opening, Samples::default())?;
        report = Trial {
            options,
            metrics: &metrics,
            request: |args: &[&[u8]], _: &[u8]| connection.command(args),
            phases: vec![open],
            counter: 0,
            nonce: 0,
            ordinary,
        }
        .measure()?;
        let expected = report["final_value"]
            .as_str()
            .ok_or_else(|| mismatch("missing final value"))?
            .to_owned();
        append(
            &mut report,
            metrics
                .observe("native_verify", 0, |_| store.verify(options, &expected))?
                .0,
        )?;
        report["native_final_value_verified"] = json!(true);
        append(
            &mut report,
            metrics
                .observe("close", 0, |_| {
                    drop(connection);
                    drop(runtime);
                    drop(store);
                    Ok(())
                })?
                .0,
        )?;
        if directory.is_some() {
            let (reopen, reopened) = metrics.observe("reopen", 1, |samples| {
                let reopened = Store::open(options, directory.as_ref())?;
                {
                    let runtime = reopened.runtime();
                    let mut connection = runtime.connect(RespVersion::Resp2);
                    let start = Instant::now();
                    let reply = connection.command(&[b"GET", &options.key])?;
                    let ns = u64::try_from(start.elapsed().as_nanos()).map_err(mismatch)?;
                    expect_bulk(&reply, expected.as_bytes())?;
                    samples.0.push(Sample {
                        kind: Kind::Get,
                        ns,
                    });
                    reopened.verify(options, &expected)?;
                }
                Ok(reopened)
            })?;
            append(&mut report, reopen)?;
            append(
                &mut report,
                metrics
                    .observe("reopen_close", 0, |_| {
                        drop(reopened);
                        drop(directory);
                        Ok(())
                    })?
                    .0,
            )?;
            report["reopen_verified"] = json!(true);
            report["reopen_scope"] = json!(
                "normal native-store close/reopen; acknowledged terminal value and direct native bytes checked; no crash/power-loss inference"
            );
        }
    }
    report["lifecycle"] = metrics.finish(lifecycle)?;
    Ok(report)
}
