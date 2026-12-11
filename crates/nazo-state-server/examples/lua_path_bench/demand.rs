//! First-use and complete-lifecycle public Lua capability observations.
//! Every object shared by an embedded connection stays in lexical ownership
//! order; close never moves mutually borrowing owners into a closure.

use super::*;
use nazo_state_server::EmbeddedConnection;

#[path = "demand/observe.rs"]
mod observe;
#[path = "demand/pulse.rs"]
mod pulse;
use observe::{Event, Meter, hex, now_ns};

const SCHEMA: &str = "pr158.lua-demand-bench.v1";
const EVAL_SOURCE: &[u8] = b"return {1,ARGV[1],redis.call('INCR',KEYS[1])}";
const FUNCTION_SOURCE: &[u8] = b"#!lua name=pr158_d_demand\nredis.register_function('pr158_d_demand_run',function(keys,args)return {2,args[1],redis.call('INCR',keys[1])}end)";
const FUNCTION_LIBRARY: &[u8] = b"pr158_d_demand";
const FUNCTION_NAME: &[u8] = b"pr158_d_demand_run";

pub(super) fn recognized(name: &str) -> bool {
    matches!(
        name,
        "demand_cold_ping"
            | "demand_cold_eval"
            | "demand_cold_function"
            | "demand_hot_get_unused"
            | "demand_hot_get_active"
            | "demand_hot_eval"
            | "demand_hot_fcall"
            | "demand_pulse_eval"
            | "demand_pulse_function"
            | "demand_reopen"
    )
}

fn family(name: &str) -> &'static str {
    if name.starts_with("demand_cold_") {
        "cold"
    } else if name.starts_with("demand_hot_") {
        "steady"
    } else {
        "activation"
    }
}

fn uses_function(name: &str) -> bool {
    name.ends_with("function") || name.ends_with("fcall")
}

struct Link<'runtime, 'store> {
    embedded: Option<EmbeddedConnection<'runtime, 'store>>,
    tcp: Option<Tcp>,
}

impl Link<'_, '_> {
    fn request(&mut self, args: &[&[u8]], encoded: &[u8]) -> RequestResult {
        if let Some(connection) = &mut self.embedded {
            connection.command(args)
        } else {
            self.tcp
                .as_mut()
                .ok_or_else(|| invalid("connection is absent"))?
                .request(encoded)
        }
    }
}

fn connect<'r, 's>(
    options: &Options,
    runtime: Option<&'r EmbeddedCommands<'s>>,
) -> io::Result<Link<'r, 's>> {
    if options.path == "embedded" {
        return Ok(Link {
            embedded: Some(
                runtime
                    .ok_or_else(|| invalid("missing embedded runtime"))?
                    .connect(RespVersion::Resp2),
            ),
            tcp: None,
        });
    }
    // The controller owns this freshly spawned loopback endpoint. INFO verifies
    // its PID after the first ACK, so neither INFO nor PING warms a cold case.
    let socket = TcpStream::connect(options.addr.as_deref().unwrap())?;
    if !socket.peer_addr()?.ip().is_loopback() {
        return Err(invalid("owned loopback endpoint required"));
    }
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(Duration::from_secs(30)))?;
    socket.set_write_timeout(Some(Duration::from_secs(30)))?;
    Ok(Link {
        embedded: None,
        tcp: Some(Tcp {
            socket,
            rx: Vec::new(),
            version: RespVersion::Resp2,
        }),
    })
}

fn call<T>(
    link: &mut Link<'_, '_>,
    events: &mut Vec<Event>,
    kind: &'static str,
    business: bool,
    args: &[&[u8]],
    validate: impl FnOnce(&[u8]) -> io::Result<T>,
) -> io::Result<(T, Event)> {
    let encoded = if link.tcp.is_some() {
        wire(args)?
    } else {
        Vec::new()
    };
    let sent = now_ns()?;
    let reply = link.request(args, &encoded)?;
    let acked = now_ns()?;
    let output = validate(&reply)?;
    let event = Event {
        kind,
        sent,
        acked,
        business,
    };
    events.push(event);
    Ok((output, event))
}

fn property<'a, 'b>(fields: &'a [Frame<'b>], name: &[u8]) -> io::Result<&'a Frame<'b>> {
    if !fields.len().is_multiple_of(2) {
        return Err(mismatch("odd function metadata field count"));
    }
    let found: Vec<_> = fields
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|pair| match &pair[0] {
            Frame::Bulk(key) if *key == name => Some(&pair[1]),
            _ => None,
        })
        .collect();
    if found.len() != 1 {
        return Err(mismatch("missing/duplicate function metadata field"));
    }
    Ok(found[0])
}

fn verify_function(reply: &[u8]) -> io::Result<()> {
    let Frame::Array(libraries) = frame(reply)? else {
        return Err(mismatch("FUNCTION LIST was not an array"));
    };
    let [Frame::Array(fields)] = libraries.as_slice() else {
        return Err(mismatch("expected exactly one function library"));
    };
    for (name, expected) in [
        (b"library_name".as_slice(), FUNCTION_LIBRARY),
        (b"engine".as_slice(), b"LUA"),
        (b"library_code".as_slice(), FUNCTION_SOURCE),
    ] {
        if !matches!(property(fields, name)?, Frame::Bulk(value) if *value == expected) {
            return Err(mismatch("persisted function library identity differs"));
        }
    }
    let Frame::Array(functions) = property(fields, b"functions")? else {
        return Err(mismatch("missing functions"));
    };
    let [Frame::Array(function)] = functions.as_slice() else {
        return Err(mismatch("expected exactly one registered function"));
    };
    if !matches!(property(function, b"name")?, Frame::Bulk(value) if *value == FUNCTION_NAME) {
        return Err(mismatch("registered function name differs"));
    }
    Ok(())
}

struct Model<'a> {
    options: &'a Options,
    counter_key: Vec<u8>,
    counter: u64,
    nonce: u64,
    counter_present: bool,
    ordinary_present: bool,
    function_present: bool,
}

impl<'a> Model<'a> {
    fn new(options: &'a Options) -> Self {
        let mut counter_key = options.key.clone();
        counter_key.extend_from_slice(b":lua");
        Self {
            options,
            counter_key,
            counter: 0,
            nonce: 0,
            counter_present: false,
            ordinary_present: false,
            function_present: false,
        }
    }

    fn prepare(&mut self, link: &mut Link<'_, '_>, events: &mut Vec<Event>) -> io::Result<()> {
        for (key, value) in [
            (self.options.key.as_slice(), GET_VALUE),
            (self.counter_key.as_slice(), b"0".as_slice()),
        ] {
            call(link, events, "set", false, &[b"SET", key, value], |reply| {
                expect_bytes(reply, b"+OK\r\n")
            })?;
        }
        self.counter_present = true;
        self.ordinary_present = true;
        if self.options.workload == "demand_hot_get_active" {
            self.business(link, events, false)?;
        }
        if self.options.workload == "demand_hot_fcall" {
            self.load(link, events)?;
        }
        Ok(())
    }

    fn load(&mut self, link: &mut Link<'_, '_>, events: &mut Vec<Event>) -> io::Result<Event> {
        let (_, event) = call(
            link,
            events,
            "function_load",
            false,
            &[b"FUNCTION", b"LOAD", FUNCTION_SOURCE],
            |reply| expect_bulk(reply, FUNCTION_LIBRARY),
        )?;
        self.function_present = true;
        Ok(event)
    }

    fn business(
        &mut self,
        link: &mut Link<'_, '_>,
        events: &mut Vec<Event>,
        function: bool,
    ) -> io::Result<Event> {
        let counter = self
            .counter
            .checked_add(1)
            .ok_or_else(|| mismatch("counter overflow"))?;
        let nonce = self
            .nonce
            .checked_add(1)
            .ok_or_else(|| mismatch("nonce overflow"))?;
        let text = nonce.to_string();
        let (kind, verb, source, id): (&'static str, &[u8], &[u8], i64) = if function {
            ("fcall", b"FCALL", FUNCTION_NAME, 2)
        } else {
            ("eval", b"EVAL", EVAL_SOURCE, 1)
        };
        let (_, event) = call(
            link,
            events,
            kind,
            true,
            &[verb, source, b"1", &self.counter_key, text.as_bytes()],
            |reply| match frame(reply)? {
                Frame::Array(values)
                    if matches!(values.as_slice(),
                        [Frame::Integer(source_id), Frame::Bulk(actual_nonce), Frame::Integer(actual)]
                        if *source_id == id && *actual_nonce == text.as_bytes() && *actual == counter as i64) =>
                {
                    Ok(())
                }
                value => Err(mismatch(format!(
                    "source id/nonce/native counter mismatch: {value:?}"
                ))),
            },
        )?;
        self.counter = counter;
        self.nonce = nonce;
        self.counter_present = true;
        Ok(event)
    }

    fn ordinary(&self, link: &mut Link<'_, '_>, events: &mut Vec<Event>) -> io::Result<Event> {
        let (_, event) = call(
            link,
            events,
            "get",
            false,
            &[b"GET", &self.options.key],
            |reply| expect_bulk(reply, GET_VALUE),
        )?;
        Ok(event)
    }

    fn steady(&mut self, link: &mut Link<'_, '_>, events: &mut Vec<Event>) -> io::Result<Event> {
        match self.options.workload.as_str() {
            "demand_hot_eval" => self.business(link, events, false),
            "demand_hot_fcall" => self.business(link, events, true),
            _ => self.ordinary(link, events),
        }
    }

    fn verify(
        &self,
        link: &mut Link<'_, '_>,
        events: &mut Vec<Event>,
        check_pid: bool,
    ) -> io::Result<Value> {
        let (counter_reply, _) = call(
            link,
            events,
            "get",
            false,
            &[b"GET", &self.counter_key],
            |reply| {
                if self.counter_present {
                    expect_bulk(reply, self.counter.to_string().as_bytes())?;
                } else {
                    expect_bytes(reply, b"$-1\r\n")?;
                }
                Ok(hex(reply))
            },
        )?;
        let ordinary_reply = if self.ordinary_present {
            Some(
                call(
                    link,
                    events,
                    "get",
                    false,
                    &[b"GET", &self.options.key],
                    |reply| {
                        expect_bulk(reply, GET_VALUE)?;
                        Ok(hex(reply))
                    },
                )?
                .0,
            )
        } else {
            None
        };
        let function_reply = if self.function_present {
            Some(
                call(
                    link,
                    events,
                    "function_list",
                    false,
                    &[b"FUNCTION", b"LIST", b"WITHCODE"],
                    |reply| {
                        verify_function(reply)?;
                        Ok(hex(reply))
                    },
                )?
                .0,
            )
        } else {
            None
        };
        if check_pid {
            call(
                link,
                events,
                "info",
                false,
                &[b"INFO", b"SERVER"],
                |reply| {
                    let Frame::Bulk(body) = frame(reply)? else {
                        return Err(mismatch("INFO SERVER was not bulk"));
                    };
                    let text = std::str::from_utf8(body).map_err(mismatch)?;
                    let pids: Vec<_> = text
                        .lines()
                        .filter_map(|line| line.strip_prefix("process_id:"))
                        .collect();
                    if pids.len() != 1
                        || pids[0].parse::<u32>().map_err(mismatch)? != self.options.pid.unwrap()
                    {
                        return Err(mismatch("owned endpoint PID differs from server CPU owner"));
                    }
                    Ok(())
                },
            )?;
        }
        Ok(
            json!({"counter": self.counter, "counter_present": self.counter_present,
            "ordinary_present": self.ordinary_present, "function_present": self.function_present,
            "counter_reply_hex": counter_reply, "ordinary_reply_hex": ordinary_reply,
            "function_reply_hex": function_reply, "native_verified": false}),
        )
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

    fn read(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        DatabaseId(0).with_key(key, |key| match self {
            Self::Memory(store) => Ok(store.read(key, |value| value.map(<[u8]>::to_vec))),
            Self::Write(store) => store.read(key, |value| value.map(<[u8]>::to_vec)),
            Self::Sync(store) => store.read(key, |value| value.map(<[u8]>::to_vec)),
        })
    }

    fn verify(&self, model: &Model<'_>) -> io::Result<()> {
        let counter = model
            .counter_present
            .then(|| model.counter.to_string().into_bytes());
        let ordinary = model.ordinary_present.then(|| GET_VALUE.to_vec());
        if self.read(&model.counter_key)? != counter || self.read(&model.options.key)? != ordinary {
            return Err(mismatch(
                "direct native bytes differ from public acknowledgements",
            ));
        }
        Ok(())
    }
}

fn cold_steps(
    options: &Options,
    meter: &Meter,
    link: &mut Link<'_, '_>,
    model: &mut Model<'_>,
    opening: observe::Stage,
    buffers: (Vec<Event>, Vec<Event>),
    phases: &mut Vec<Value>,
) -> io::Result<Value> {
    let opening = meter.freeze(opening)?;
    let mut first = meter.quiet_stage("first", buffers.0)?;
    let event = match options.workload.as_str() {
        "demand_cold_ping" => {
            call(
                link,
                &mut first.events,
                "ping",
                false,
                &[b"PING"],
                |reply| expect_bytes(reply, b"+PONG\r\n"),
            )?
            .1
        }
        "demand_cold_eval" => model.business(link, &mut first.events, false)?,
        _ => model.load(link, &mut first.events)?,
    };
    let first = meter.freeze(first)?;
    let business = if options.workload == "demand_cold_function" {
        let mut stage = meter.quiet_stage("business_first", buffers.1)?;
        let event = model.business(link, &mut stage.events, true)?;
        Some((event, meter.freeze(stage)?))
    } else {
        None
    };
    // These real observations occur after the complete business ACK. Their
    // cost remains in the lifecycle; they are not fabricated phase snapshots.
    let observed_ns = now_ns()?;
    let after = meter.memory()?;
    let mut detail = json!({"first_request": event.value(),
        "cold_after_memory":{"observed_ns":observed_ns,"memory":after}});
    phases.push(meter.materialize(opening)?);
    phases.push(meter.materialize(first)?);
    if let Some((event, stage)) = business {
        detail["business_first_request"] = event.value();
        phases.push(meter.materialize(stage)?);
    }
    Ok(detail)
}

fn steps(
    options: &Options,
    meter: &Meter,
    runtime: Option<&EmbeddedCommands<'_>>,
    link: &mut Link<'_, '_>,
    model: &mut Model<'_>,
    phases: &mut Vec<Value>,
) -> io::Result<Value> {
    let mut detail = json!({});
    match family(&options.workload) {
        "cold" => {
            return Err(invalid(
                "cold observation requires the quiet constructor chain",
            ));
        }
        "steady" => {
            let mut prepare = meter.stage("prepare", 3)?;
            model.prepare(link, &mut prepare.events)?;
            phases.push(meter.finish_stage(prepare)?);
            let mut cold = meter.stage("cold", 1)?;
            model.steady(link, &mut cold.events)?;
            phases.push(meter.finish_stage(cold)?);
            let mut warmup = meter.stage("warmup", options.warmup_samples)?;
            for _ in 0..options.warmup_samples {
                model.steady(link, &mut warmup.events)?;
            }
            phases.push(meter.finish_stage(warmup)?);
            let mut measure = meter.stage("measure", options.min_samples)?;
            let start = Instant::now();
            while measure.events.len() < options.min_samples || start.elapsed() < options.seconds {
                model.steady(link, &mut measure.events)?;
                if measure.events.len().is_multiple_of(1024) {
                    eprintln!(
                        "{}",
                        json!({"schema": "pr158.lua-demand-progress.v1", "stage": "measure_partial",
                        "commands": measure.events.len(), "elapsed_ns": start.elapsed().as_nanos()})
                    );
                }
            }
            phases.push(meter.finish_stage(measure)?);
        }
        _ => {
            let mut prepare = meter.stage("prepare", 2)?;
            model.prepare(link, &mut prepare.events)?;
            phases.push(meter.finish_stage(prepare)?);
            let (report, stage) = pulse::run(options, meter, runtime, model)?;
            detail["pulse"] = report;
            phases.push(stage);
        }
    }
    Ok(detail)
}

fn recover(options: &Options) -> io::Result<Value> {
    let original = options
        .demand_reopen_case
        .as_deref()
        .ok_or_else(|| invalid("reopen case missing"))?;
    if !recognized(original)
        || original == "demand_reopen"
        || options.path != "tcp"
        || options.mode == "memory"
    {
        return Err(invalid("invalid durable reopen request"));
    }
    let mut model = Model::new(options);
    model.counter = options
        .demand_expected_counter
        .ok_or_else(|| invalid("reopen counter missing"))?;
    model.counter_present = original != "demand_cold_ping";
    model.ordinary_present = family(original) != "cold";
    model.function_present = uses_function(original);
    let meter = Meter::new(options)?;
    let life = meter.stamp()?;
    let mut stage = meter.stage("reopen", 4)?;
    let mut link = connect(options, None)?;
    let terminal = model.verify(&mut link, &mut stage.events, true)?;
    let reopen = meter.finish_stage(stage)?;
    let closing = meter.stage("reopen_close", 0)?;
    drop(link);
    let close = meter.finish_stage(closing)?;
    Ok(
        json!({"schema": "pr158.lua-demand-reopen.v1", "status": "ok", "workload": original,
        "path": "tcp", "mode": options.mode, "terminal": terminal,
        "protocol":"RESP2", "clock":"CLOCK_MONOTONIC", "all_replies_verified":true,
        "pids":{"driver":meter.driver_pid,"server":meter.server_pid},
        "phases": [reopen, close], "lifecycle": meter.finish(life)?, "verified": true}),
    )
}

pub(super) fn run(options: &Options) -> io::Result<Value> {
    if options.workload == "demand_reopen" {
        return recover(options);
    }
    if options.resp != 2 || options.embedded_api != "command" || options.catalog_state != "as-is" {
        return Err(invalid(
            "demand study requires RESP2 command API and an unprimed catalog",
        ));
    }
    let meter = Meter::new(options)?;
    let cold = family(&options.workload) == "cold";
    let life = if cold {
        meter.quiet_stamp()?
    } else {
        meter.stamp()?
    };
    let first_buffer = Vec::with_capacity(usize::from(cold));
    let business_buffer =
        Vec::with_capacity(usize::from(options.workload == "demand_cold_function"));
    let mut phases = Vec::new();
    let mut model = Model::new(options);
    let opening = if cold {
        meter.quiet_stage("open", Vec::new())?
    } else {
        meter.stage("open", 0)?
    };
    let constructor_start_ns = opening.start_ns();
    let directory = if options.path == "embedded" && options.mode != "memory" {
        Some(Directory::new(&options.data_root)?)
    } else {
        None
    };
    let store = if options.path == "embedded" {
        Some(Store::open(options, directory.as_ref())?)
    } else {
        None
    };
    let runtime = store.as_ref().map(Store::runtime);
    let mut link = connect(options, runtime.as_ref())?;
    let mut report = if cold {
        cold_steps(
            options,
            &meter,
            &mut link,
            &mut model,
            opening,
            (first_buffer, business_buffer),
            &mut phases,
        )?
    } else {
        phases.push(meter.finish_stage(opening)?);
        steps(
            options,
            &meter,
            runtime.as_ref(),
            &mut link,
            &mut model,
            &mut phases,
        )?
    };
    let mut verify = meter.stage("verify", 4)?;
    let mut terminal = model.verify(&mut link, &mut verify.events, options.path == "tcp")?;
    phases.push(meter.finish_stage(verify)?);
    if let Some(store) = &store {
        let verify_native = meter.stage("native_verify", 0)?;
        store.verify(&model)?;
        terminal["native_verified"] = json!(true);
        phases.push(meter.finish_stage(verify_native)?);
    }
    let closing = meter.stage("close", 0)?;
    drop(link);
    drop(runtime);
    drop(store);
    phases.push(meter.finish_stage(closing)?);
    let mut reopened = None;
    if directory.is_some() {
        let mut reopening = meter.stage("reopen", 4)?;
        let store = Store::open(options, directory.as_ref())?;
        let runtime = store.runtime();
        let mut link = connect(options, Some(&runtime))?;
        let mut state = model.verify(&mut link, &mut reopening.events, false)?;
        store.verify(&model)?;
        state["native_verified"] = json!(true);
        phases.push(meter.finish_stage(reopening)?);
        let closing = meter.stage("reopen_close", 0)?;
        drop(link);
        drop(runtime);
        drop(store);
        drop(directory);
        phases.push(meter.finish_stage(closing)?);
        reopened = Some(state);
    }
    report["schema"] = json!(SCHEMA);
    report["status"] = json!("ok");
    report["family"] = json!(family(&options.workload));
    report["path"] = json!(options.path);
    report["mode"] = json!(options.mode);
    report["workload"] = json!(options.workload);
    report["protocol"] = json!("RESP2");
    report["clock"] = json!("CLOCK_MONOTONIC");
    report["pids"] = json!({"driver": meter.driver_pid, "server": meter.server_pid});
    report["settings"] = json!({"seconds": options.seconds.as_secs_f64(), "min_commands": options.min_samples,
        "warmup": options.warmup_samples, "rate": 5000, "window_commands": 10000,
        "window_ns": 2000000000_u64, "seed": 15807, "start_lead_ns": 20000000_u64});
    report["constructor_start_ns"] = json!(constructor_start_ns);
    report["phases"] = json!(phases);
    report["terminal"] = terminal;
    report["reopen_terminal"] = json!(reopened);
    report["final_nonce"] = json!(model.nonce);
    report["all_replies_verified"] = json!(true);
    report["lifecycle"] = meter.finish(life)?;
    report["observation_scope"] = json!(
        "all source preparation, observation buffers, histogram materialization and close charged to full lifecycle; phase clocks exclude their buffer preallocation/histogram formatting; Embedded RSS includes driver buffers; first event samples do not establish P99; no forced GC or trim"
    );
    Ok(report)
}
