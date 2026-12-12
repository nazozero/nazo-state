// New source-only draft. It does not alter or invoke frozen::main/measure.
// This file is included inside a child module of the exact frozen driver.
use super::*;
include!("fixture-digests.rs");

const SUPPLEMENT_VERSION: &str = "pr158-compiled-body-fixed-phases-draft-r1";
const NOSCRIPT_REPLY: &[u8] = b"-NOSCRIPT No matching script. Please use EVAL.\r\n";

struct BodyFixture {
    source: Vec<u8>,
    digest: &'static [u8],
    reply: Vec<u8>,
}
fn fixture(name: &str) -> io::Result<BodyFixture> {
    let (source, digest, reply) = match name {
        "tiny" => (b"return 7\n".to_vec(), PRIMARY_DIGESTS[0], b":7\r\n".to_vec()),
        "parse_heavy" => {
            let mut source = String::from("local total = 0\n");
            for i in 1..=256 {
                source.push_str(&format!("total = total + {i}\n"));
            }
            source.push_str("return total\n");
            (source.into_bytes(), PRIMARY_DIGESTS[1], b":32896\r\n".to_vec())
        }
        "over_image_limit" => {
            let source = format!("local s = '{}'\nreturn #s\n", "x".repeat(72 * 1024));
            (source.into_bytes(), PRIMARY_DIGESTS[2], b":73728\r\n".to_vec())
        }
        "large_comment" => {
            // Equal source length to over_image_limit, different encoded-body intent.
            let length = b"local s = ''\nreturn #s\n".len() + 72 * 1024;
            let mut source = String::from("--");
            source.push_str(&"x".repeat(length - 2 - 1 - b"return 7\n".len()));
            source.push_str("\nreturn 7\n");
            (source.into_bytes(), PRIMARY_DIGESTS[3], b":7\r\n".to_vec())
        }
        _ => return Err(invalid("unknown ordinal fixture")),
    };
    Ok(BodyFixture { source, digest, reply })
}
fn lru_fixtures() -> Vec<BodyFixture> {
    (0..501)
        .map(|i| BodyFixture {
            source: format!("return {}\n", 100000 + i).into_bytes(),
            digest: LRU_DIGESTS[i],
            reply: format!(":{}\r\n", 100000 + i).into_bytes(),
        })
        .collect()
}
fn pressure_fixtures() -> Vec<BodyFixture> {
    let literal = "x".repeat(48 * 1024);
    (0..86)
        .map(|i| BodyFixture {
            source: format!("local s = '{literal}'\nreturn #s + {i}\n").into_bytes(),
            digest: PRESSURE_DIGESTS[i],
            reply: format!(":{}\r\n", 48 * 1024 + i).into_bytes(),
        })
        .collect()
}
fn eval_into(batch: &mut Batch, f: &BodyFixture, by_sha: bool) {
    let argv = if by_sha {
        vec![b"EVALSHA".to_vec(), f.digest.to_vec(), b"0".to_vec()]
    } else {
        vec![b"EVAL".to_vec(), f.source.clone(), b"0".to_vec()]
    };
    batch.add(argv, &f.reply);
}
fn eval_batch(fixtures: &[BodyFixture], by_sha: bool) -> Batch {
    let mut batch = Batch::default();
    for f in fixtures {
        eval_into(&mut batch, f, by_sha);
    }
    batch
}
fn load_batch(fixtures: &[BodyFixture]) -> Batch {
    let mut batch = Batch::default();
    for f in fixtures {
        let mut reply = Vec::new();
        bulk(&mut reply, f.digest);
        batch.add(
            vec![b"SCRIPT".to_vec(), b"LOAD".to_vec(), f.source.clone()],
            &reply,
        );
    }
    batch
}
fn exists_batch(fixtures: &[&BodyFixture], flags: &[bool]) -> Batch {
    assert_eq!(fixtures.len(), flags.len());
    assert!(!fixtures.is_empty() && fixtures.len() + 2 <= MAX_ARGV);
    let mut argv = vec![b"SCRIPT".to_vec(), b"EXISTS".to_vec()];
    argv.extend(fixtures.iter().map(|f| f.digest.to_vec()));
    let mut reply = format!("*{}\r\n", flags.len()).into_bytes();
    for flag in flags {
        reply.extend_from_slice(if *flag { b":1\r\n" } else { b":0\r\n" });
    }
    let mut batch = Batch::default();
    batch.add(argv, &reply);
    batch
}
fn all_exists(fixtures: &[BodyFixture], present: bool) -> Batch {
    exists_batch(&fixtures.iter().collect::<Vec<_>>(), &vec![present; fixtures.len()])
}
fn flush_batch(asynchronous: bool) -> Batch {
    let mut batch = Batch::default();
    batch.add(
        vec![
            b"SCRIPT".to_vec(),
            b"FLUSH".to_vec(),
            if asynchronous { b"ASYNC".to_vec() } else { b"SYNC".to_vec() },
        ],
        b"+OK\r\n",
    );
    batch
}
fn noscript_batch(fixture: &BodyFixture) -> Batch {
    let mut batch = Batch::default();
    batch.add(
        vec![b"EVALSHA".to_vec(), fixture.digest.to_vec(), b"0".to_vec()],
        NOSCRIPT_REPLY,
    );
    batch
}
fn ping_batch() -> Batch {
    let mut batch = Batch::default();
    batch.add(vec![b"PING".to_vec()], b"+PONG\r\n");
    batch
}

struct FixedStep {
    name: String,
    batch: usize,
}
struct FixedPlan {
    scenario: String,
    method: String,
    batches: Vec<Batch>,
    steps: Vec<FixedStep>,
}
impl FixedPlan {
    fn new(scenario: &str, method: &str) -> Self {
        Self {
            scenario: scenario.to_owned(),
            method: method.to_owned(),
            batches: Vec::new(),
            steps: Vec::new(),
        }
    }
    fn batch(&mut self, batch: Batch) -> usize {
        self.batches.push(batch);
        self.batches.len() - 1
    }
    fn step(&mut self, name: impl Into<String>, batch: usize) {
        self.steps.push(FixedStep { name: name.into(), batch });
    }
    fn maximum_reply(&self) -> usize {
        self.batches.iter().map(|b| b.rep.len()).max().unwrap_or(0)
    }
    fn request_payload_bytes_stored(&self) -> u64 {
        self.batches.iter().map(|b| b.req.len() as u64).sum()
    }
    fn planned_commands(&self) -> u64 {
        self.steps.iter().map(|s| self.batches[s.batch].commands).sum()
    }
    fn planned_request_bytes(&self) -> u64 {
        self.steps.iter().map(|s| self.batches[s.batch].req.len() as u64).sum()
    }
}
fn ordinal_plan(name: &str, method: &str) -> io::Result<FixedPlan> {
    if method != "eval" && method != "evalsha" {
        return Err(invalid("ordinal method must be eval or evalsha"));
    }
    let fixture = fixture(name)?;
    let fixtures = [fixture];
    let mut plan = FixedPlan::new(name, method);
    let eval = plan.batch(eval_batch(&fixtures, false));
    let invoke = if method == "evalsha" {
        let load = plan.batch(load_batch(&fixtures));
        let fence = plan.batch(ping_batch());
        plan.step("script_load", load);
        plan.step("script_load_fence", fence);
        plan.batch(eval_batch(&fixtures, true))
    } else {
        eval
    };
    // Fresh store/service is a runner precondition. No initial SCRIPT command
    // prewarms the first EVAL. All replies are checked inside their call interval.
    for ordinal in 1..=3 {
        plan.step(format!("call_{ordinal}"), invoke);
    }
    let present = plan.batch(all_exists(&fixtures, true));
    let absent = plan.batch(all_exists(&fixtures, false));
    let noscript = plan.batch(noscript_batch(&fixtures[0]));
    let sync = plan.batch(flush_batch(false));
    let asynchronous = plan.batch(flush_batch(true));
    plan.step("resident_exists", present);
    plan.step("flush_sync", sync);
    plan.step("flushed_exists", absent);
    plan.step("flushed_noscript", noscript);
    for ordinal in 1..=3 {
        plan.step(format!("post_flush_eval_{ordinal}"), eval);
    }
    plan.step("flush_async", asynchronous);
    plan.step("final_exists", absent);
    plan.step("final_noscript", noscript);
    Ok(plan)
}
fn lifecycle_plan(name: &str) -> io::Result<FixedPlan> {
    let mut plan = FixedPlan::new(name, "none");
    let sync = plan.batch(flush_batch(false));
    let asynchronous = plan.batch(flush_batch(true));
    match name {
        "lru_501" => {
            let fs = lru_fixtures();
            let eval500 = plan.batch(eval_batch(&fs[..500], false));
            let sha500 = plan.batch(eval_batch(&fs[..500], true));
            let present500 = plan.batch(all_exists(&fs[..500], true));
            let newcomer = plan.batch(eval_batch(&fs[500..], false));
            let eviction = plan.batch(exists_batch(&[&fs[0], &fs[1], &fs[500]], &[false, true, true]));
            let victim = plan.batch(noscript_batch(&fs[0]));
            let last = plan.batch(noscript_batch(&fs[500]));
            let refs: Vec<_> = fs.iter().collect();
            let mut expected = vec![true; 501];
            expected[500] = false;
            let repopulated = plan.batch(exists_batch(&refs, &expected));
            let absent = plan.batch(all_exists(&fs, false));
            plan.step("eval_fill_500", eval500);
            plan.step("eval_repeat_500", eval500);
            plan.step("evalsha_500", sha500);
            plan.step("exists_500", present500);
            plan.step("eval_new_501", newcomer);
            plan.step("eviction_exists", eviction);
            plan.step("evicted_noscript", victim);
            plan.step("eval_repopulate_500", eval500);
            plan.step("eval_rewarm_500", eval500);
            plan.step("repopulated_exists", repopulated);
            plan.step("flush_sync", sync);
            plan.step("flushed_exists_501", absent);
            plan.step("flushed_noscript_first", victim);
            plan.step("flushed_noscript_last", last);
        }
        "pinned_501" => {
            let fs = lru_fixtures();
            let load501 = plan.batch(load_batch(&fs));
            let present = plan.batch(all_exists(&fs, true));
            let sha501 = plan.batch(eval_batch(&fs, true));
            let last_sha = plan.batch(eval_batch(&fs[500..], true));
            let absent = plan.batch(all_exists(&fs, false));
            let first_missing = plan.batch(noscript_batch(&fs[0]));
            let last_missing = plan.batch(noscript_batch(&fs[500]));
            let reload_first = plan.batch(load_batch(&fs[..1]));
            let first_sha = plan.batch(eval_batch(&fs[..1], true));
            plan.step("script_load_501", load501);
            plan.step("pinned_exists_501", present);
            plan.step("evalsha_first_501", sha501);
            plan.step("evalsha_second_501", sha501);
            for ordinal in 1..=3 {
                plan.step(format!("last_source_repeat_{ordinal}"), last_sha);
            }
            plan.step("flush_async", asynchronous);
            plan.step("flushed_exists_501", absent);
            plan.step("flushed_noscript_first", first_missing);
            plan.step("flushed_noscript_last", last_missing);
            plan.step("reload_first", reload_first);
            plan.step("reload_sha_first", first_sha);
            plan.step("reload_sha_second", first_sha);
            plan.step("flush_sync", sync);
            plan.step("final_exists_501", absent);
            plan.step("final_noscript_first", first_missing);
        }
        "flush_32" => {
            let fs = [fixture("tiny")?];
            let mut triple = Batch::default();
            for _ in 0..3 {
                eval_into(&mut triple, &fs[0], false);
            }
            let triple = plan.batch(triple);
            let absent = plan.batch(all_exists(&fs, false));
            let missing = plan.batch(noscript_batch(&fs[0]));
            for round in 0..32 {
                // This lifecycle phase reports the whole three-call interval,
                // not individual ordinal costs. The ordinal scenarios do that.
                plan.step(format!("round_{round:02}_three_calls"), triple);
                plan.step(format!("round_{round:02}_flush"), if round % 2 == 0 { sync } else { asynchronous });
                plan.step(format!("round_{round:02}_noscript"), missing);
            }
            plan.step("last_three_calls", triple);
            plan.step("final_flush_sync", sync);
            plan.step("final_exists", absent);
            plan.step("final_noscript", missing);
        }
        "byte_pressure_4m" => {
            let fs = pressure_fixtures();
            let eval86 = plan.batch(eval_batch(&fs, false));
            let sha86 = plan.batch(eval_batch(&fs, true));
            let present = plan.batch(all_exists(&fs, true));
            let absent = plan.batch(all_exists(&fs, false));
            let first = plan.batch(noscript_batch(&fs[0]));
            let last = plan.batch(noscript_batch(&fs[85]));
            // 86 * 48KiB = 4,227,072 literal bytes, below 500 sources.
            // Public correctness does not assert which actual Vec capacities
            // were retained. The exact retention counter is private.
            plan.step("eval_first_86", eval86);
            plan.step("eval_second_86", eval86);
            plan.step("eval_third_86", eval86);
            plan.step("pressure_exists_86", present);
            plan.step("evalsha_pressure_86", sha86);
            plan.step("flush_sync", sync);
            plan.step("flushed_exists_86", absent);
            plan.step("flushed_noscript_first", first);
            plan.step("flushed_noscript_last", last);
            plan.step("refill_first_86", eval86);
            plan.step("refill_second_86", eval86);
            plan.step("flush_async", asynchronous);
            plan.step("final_exists_86", absent);
            plan.step("final_noscript_first", first);
            plan.step("final_noscript_last", last);
        }
        _ => return Err(invalid("unknown lifecycle scenario")),
    }
    Ok(plan)
}
struct FixedRecord {
    step: usize,
    wall_ns: u64,
    complete: bool,
    error: Option<String>,
}
fn quoted(out: &mut impl Write, value: &str) -> io::Result<()> {
    out.write_all(b"\"")?;
    for c in value.chars() {
        match c {
            '"' => out.write_all(b"\\\"")?,
            '\\' => out.write_all(b"\\\\")?,
            '\n' => out.write_all(b"\\n")?,
            '\r' => out.write_all(b"\\r")?,
            '\t' => out.write_all(b"\\t")?,
            c if c < '\u{20}' => write!(out, "\\u{:04x}", c as u32)?,
            c => write!(out, "{c}")?,
        }
    }
    out.write_all(b"\"")
}
fn checkpoint(
    phase: &str,
    boundary_wall_ns: Option<u64>,
    plan: &FixedPlan,
    records: &[FixedRecord],
    wait: bool,
) -> io::Result<()> {
    {
        let mut out = io::stdout().lock();
        write!(out, "{{\"version\":\"{SUPPLEMENT_VERSION}\",\"phase\":")?;
        quoted(&mut out, phase)?;
        write!(out, ",\"scenario\":")?;
        quoted(&mut out, &plan.scenario)?;
        write!(out, ",\"method\":")?;
        quoted(&mut out, &plan.method)?;
        write!(
            out,
            ",\"debug_assertions\":{},\"fixed_calls_only\":true,\"p99_reportable\":false,\"boundary_wall_ns\":",
            cfg!(debug_assertions),
        )?;
        match boundary_wall_ns {
            Some(value) => write!(out, "{value}")?,
            None => out.write_all(b"null")?,
        }
        write!(
            out,
            ",\"planned_steps\":{},\"planned_commands\":{},\"planned_request_bytes\":{},\"batch_request_payload_bytes_stored\":{},\"records\":[",
            plan.steps.len(), plan.planned_commands(), plan.planned_request_bytes(), plan.request_payload_bytes_stored(),
        )?;
        for (index, record) in records.iter().enumerate() {
            if index != 0 {
                out.write_all(b",")?;
            }
            let step = &plan.steps[record.step];
            let batch = &plan.batches[step.batch];
            write!(out, "{{\"step\":{},\"name\":", record.step)?;
            quoted(&mut out, &step.name)?;
            write!(
                out,
                ",\"wall_ns\":{},\"complete\":{},\"planned_commands\":{},\"planned_request_bytes\":{},\"planned_reply_bytes\":{},\"completed_commands\":",
                record.wall_ns, record.complete, batch.commands, batch.req.len(), batch.rep.len(),
            )?;
            if record.complete {
                write!(out, "{}", batch.commands)?;
            } else {
                out.write_all(b"null")?;
            }
            out.write_all(b",\"error\":")?;
            match &record.error {
                Some(error) => quoted(&mut out, error)?,
                None => out.write_all(b"null")?,
            }
            out.write_all(b"}")?;
        }
        write!(out, "],\"complete\":{}}}\n", phase == "complete")?;
        out.flush()?;
    }
    if wait {
        // Same one-line/ACK protocol as frozen::barrier; one JSON line only.
        if io::stdin().read_line(&mut String::new())? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    }
    Ok(())
}
fn execute_fixed(
    plan: &FixedPlan,
    records: &mut Vec<FixedRecord>,
    mut run: impl FnMut(&Batch) -> io::Result<()>,
) -> io::Result<()> {
    for (index, step) in plan.steps.iter().enumerate() {
        let at = Instant::now();
        let outcome = run(&plan.batches[step.batch]);
        let elapsed = nanos(at);
        match outcome {
            Ok(()) => {
                records.push(FixedRecord { step: index, wall_ns: elapsed, complete: true, error: None });
                checkpoint(&step.name, None, plan, records, true)?;
            }
            Err(error) => {
                records.push(FixedRecord { step: index, wall_ns: elapsed, complete: false, error: Some(error.to_string()) });
                checkpoint("failed", None, plan, records, false)?;
                return Err(error);
            }
        }
    }
    Ok(())
}
fn tcp_fixed(port: u16, plan: &FixedPlan, records: &mut Vec<FixedRecord>) -> io::Result<()> {
    // Reply storage is harness state, allocated before the first checkpoint.
    let mut reply = vec![0_u8; plan.maximum_reply()];
    checkpoint("harness_ready", None, plan, records, true)?;
    let at = Instant::now();
    let mut socket = TcpStream::connect(("127.0.0.1", port))?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(Duration::from_secs(30)))?;
    socket.set_write_timeout(Some(Duration::from_secs(30)))?;
    checkpoint("transport_connected", Some(nanos(at)), plan, records, true)?;
    execute_fixed(plan, records, |batch| {
        socket.write_all(&batch.req)?;
        socket.read_exact(&mut reply[..batch.rep.len()])?;
        same_reply(&reply[..batch.rep.len()], &batch.rep)
    })?;
    let at = Instant::now();
    drop(socket);
    checkpoint("transport_dropped", Some(nanos(at)), plan, records, true)?;
    // Server still exists: its exit/ownership/quiescence belongs to the outer
    // runner. This line does not assert a server destructor or process balance.
    checkpoint("complete", None, plan, records, false)
}
#[cfg(embedded_commands)]
fn memory_fixed(plan: &FixedPlan, records: &mut Vec<FixedRecord>) -> io::Result<()> {
    use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
    checkpoint("harness_ready", None, plan, records, true)?;
    let at = Instant::now();
    let store = ByteStore::new(nazo_state::default_shard_count());
    checkpoint("store_constructed", Some(nanos(at)), plan, records, true)?;
    let at = Instant::now();
    let runtime = EmbeddedCommands::memory(&store);
    checkpoint("runtime_constructed", Some(nanos(at)), plan, records, true)?;
    let at = Instant::now();
    let mut connection = runtime.connect(RespVersion::Resp2);
    checkpoint("connection_constructed", Some(nanos(at)), plan, records, true)?;
    execute_fixed(plan, records, |batch| {
        for (_, frame, expected) in &batch.frames {
            let reply = connection.request(&batch.req[frame.clone()])?;
            same_reply(&reply, &batch.rep[expected.clone()])?;
            // The response Vec's Drop is inside the measured call interval.
        }
        Ok(())
    })?;
    let at = Instant::now();
    drop(connection);
    checkpoint("connection_dropped", Some(nanos(at)), plan, records, true)?;
    let at = Instant::now();
    drop(runtime);
    checkpoint("runtime_dropped", Some(nanos(at)), plan, records, true)?;
    let at = Instant::now();
    drop(store);
    checkpoint("store_dropped", Some(nanos(at)), plan, records, true)?;
    checkpoint("complete", None, plan, records, false)
}
pub fn supplement_main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 5 {
        return Err(invalid("usage: supplement MODE TARGET SCENARIO METHOD; MODE=tcp|memory; METHOD=eval|evalsha|none"));
    }
    let plan = if args[4] == "none" {
        lifecycle_plan(&args[3])?
    } else {
        ordinal_plan(&args[3], &args[4])?
    };
    let mut records = Vec::with_capacity(plan.steps.len());
    match args[1].as_str() {
        "tcp" => tcp_fixed(args[2].parse().map_err(|_| invalid("PORT"))?, &plan, &mut records),
        #[cfg(embedded_commands)]
        "memory" if args[2] == "-" => memory_fixed(&plan, &mut records),
        _ => Err(invalid("unsupported surface/target; no fallback to a different engine")),
    }
}
