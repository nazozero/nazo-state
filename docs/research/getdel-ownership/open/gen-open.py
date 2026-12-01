from pathlib import Path
import subprocess
D=Path(__file__).resolve().parent
root=D.parent/'src'
dest=root/'acceptance/causal_open'
dest.mkdir(exist_ok=True)
def swap(s,a,b):
    assert s.count(a)==1,(s.count(a),a)
    return s.replace(a,b)
def put(p,s):
    p.write_text(s,encoding='utf8',newline='\n')
s=subprocess.check_output(['git','-C',str(root),'show','HEAD:acceptance/open/main.rs'],text=True)
# The stock modules remain at their original paths. This only copies the workload driver.
for line in s.splitlines():
    if line.startswith('mod '):
        name=line.removeprefix('mod ').removesuffix(';')
        if (root/'acceptance/open'/f'{name}.rs').is_file():
            put(dest/f'{name}.rs',subprocess.check_output(['git','-C',str(root),'show',f'HEAD:acceptance/open/{name}.rs'],text=True))
s=swap(s,'fn run(c: Config) -> Result<Value> {','fn run(c: Config) -> Result<Value> {\n    if let Ok(cpu)=std::env::var("CAUSAL_AUX"){pin(Some(cpu.parse().map_err(err)?))?;}')
s=swap(s,'struct WorkerInput {','''struct WarmFence {
    drained: Barrier,
    released: Barrier,
    measurement: OnceLock<Instant>,
}

struct WorkerInput {''')
s=swap(s,'    epoch: Arc<OnceLock<Instant>>,\n    windows:', '    epoch: Arc<OnceLock<Instant>>,\n    fence: Option<Arc<WarmFence>>,\n    windows:')
s=swap(s,'        epoch,\n        windows,\n        total_jobs,','        epoch,\n        fence,\n        windows,\n        total_jobs,')
s=swap(s,'    let measured_start = origin + Duration::from_millis(c.warmup_ms);\n    let measured_end = origin + total_duration;\n    let mut measured_thread_before', '''    let warm = Duration::from_millis(c.warmup_ms);
    let nominal_start=origin+warm;
    let mut measured_start=nominal_start;
    let mut measured_end=origin+total_duration;
    let mut arrival_base=origin;
    let mut measured_thread_before''')
s=swap(s,'        let arrival = origin + Duration::from_nanos(scheduled_offset);\n        let random = mix(j ^ c.seed);','''        let offset=Duration::from_nanos(scheduled_offset);
        let measured=offset>=warm;
        if measured && measured_thread_before.is_none() {
            if let Some(f)=&fence {
                f.drained.wait();
                f.released.wait();
                measured_start=*f.measurement.get().unwrap();
                measured_end=measured_start+Duration::from_millis(c.duration_ms);
                arrival_base=measured_start-warm;
            }
        }
        let arrival=arrival_base+offset;
        let generator_start=TRACE.then(Instant::now);
        let random = mix(j ^ c.seed);''')
s=swap(s,'        let cpu_before_wait = CPU.then(|| cpu_stamp(origin));','        let generator_end=TRACE.then(Instant::now);\n        let cpu_before_wait = CPU.then(|| cpu_stamp(origin));')
s=swap(s,'        let measured = arrival >= measured_start;\n        if measured','        if measured')
s=swap(s,'    previous_finish_ns: i64,\n    before_wait_ns:','    previous_finish_ns: i64,\n    generator_start_ns: i64,\n    generator_end_ns: i64,\n    before_wait_ns:')
s=swap(s,'                previous_finish_ns: relative_ns(last_finish, origin),\n                before_wait_ns:', '''                previous_finish_ns: relative_ns(last_finish, origin),
                generator_start_ns:relative_ns(generator_start.unwrap(), origin),
                generator_end_ns:relative_ns(generator_end.unwrap(), origin),
                before_wait_ns:''')
s=swap(s,'    warm_backlog_ns: u64,\n    first_measured_start', '    warm_backlog_ns: u64,\n    nominal_warm_backlog_ns:u64,\n    first_measured_start')
s=swap(s,'        first_measured_start_ns: first_measured_start\n','        nominal_warm_backlog_ns:last_warm_finish.saturating_duration_since(nominal_start).as_nanos()as u64,\n        first_measured_start_ns: first_measured_start\n')
s=swap(s,'fn write_trace(file: std::fs::File, workers: &[Vec<TraceRecord>], c: &Config) -> Result<Value>', 'fn write_trace(file: std::fs::File, workers: &[Vec<TraceRecord>], c: &Config, shift:Duration) -> Result<Value>')
s=swap(s,'previous_finish_ns,before_wait_ns,after_wait_ns','previous_finish_ns,generator_start_ns,generator_end_ns,before_wait_ns,after_wait_ns')
s=swap(s,'            let arrival = u128::from(v.job) * 1_000_000_000 / u128::from(c.rate);','''            let arrival = u128::from(v.job) * 1_000_000_000 / u128::from(c.rate)
                + if v.measured {shift.as_nanos()} else {0};''')
s=swap(s,'                "{worker},{cpu},{},{},{},{},{arrival},{},{},{},{},{},{}",','                "{worker},{cpu},{},{},{},{},{arrival},{},{},{},{},{},{},{},{}",')
s=swap(s,'                v.previous_finish_ns,\n                v.before_wait_ns,','                v.previous_finish_ns,\n                v.generator_start_ns,\n                v.generator_end_ns,\n                v.before_wait_ns,')
s=swap(s,'    let backgrounds = usize::from(c.checkpoint_ms > 0) + usize::from(c.maintenance_ms > 0);','''    let backgrounds = usize::from(c.checkpoint_ms > 0) + usize::from(c.maintenance_ms > 0);
    let fence_on=std::env::var_os("CAUSAL_WARM_FENCE").is_some();
    assert!(!fence_on || (backgrounds==0 && c.warmup_ms>0));
    let fence=fence_on.then(||Arc::new(WarmFence{
        drained:Barrier::new(c.workers+1),released:Barrier::new(c.workers+1),measurement:OnceLock::new(),
    }));''')
s=swap(s,'    let expected_measured = total_jobs - warmup_jobs;','    let expected_measured = total_jobs - warmup_jobs;\n    assert!(!fence_on || expected_measured>=c.workers as u64);')
s=swap(s,'            epoch,\n            windows,\n            total_jobs,','            epoch,\n            fence:fence.clone(),\n            windows,\n            total_jobs,')
s=swap(s,'''    let measured_start = origin + Duration::from_millis(c.warmup_ms);
    let measured_end = origin + total_duration;
    wait_until(measured_start, 0);
    let snapshot_time = Instant::now();''','''    let nominal_start=origin+Duration::from_millis(c.warmup_ms);
    let pre_memory=if let Some(f)=&fence {
        f.drained.wait();
        Some((memory(std::process::id()),c.server_pid.map(memory)))
    }else{
        wait_until(nominal_start,0);
        None
    };
    let snapshot_time = Instant::now();''')
s=swap(s,'''    let memory_before = memory(std::process::id());
    let server_memory_before = c.server_pid.map(memory);''','''    let (memory_before,server_memory_before)=pre_memory.unwrap_or_else(||(memory(std::process::id()),c.server_pid.map(memory)));
    let measured_start=if let Some(f)=&fence {
        let start=Instant::now()+Duration::from_micros(250);
        f.measurement.set(start).unwrap();
        f.released.wait();
        start
    }else{nominal_start};
    let measured_end=measured_start+Duration::from_millis(c.duration_ms);''')
s=swap(s,'    let mut warmup_backlog_ns = 0u64;\n','    let mut warmup_backlog_ns = 0u64;\n    let mut nominal_warmup_backlog_ns=0u64;\n')
s=swap(s,'            warm_backlog_ns: warm_backlog,\n            first_measured_start_ns:', '            warm_backlog_ns: warm_backlog,\n            nominal_warm_backlog_ns:nominal_warm,\n            first_measured_start_ns:')
s=swap(s,'        warmup_backlog_ns = warmup_backlog_ns.max(warm_backlog);','        warmup_backlog_ns = warmup_backlog_ns.max(warm_backlog);\n        nominal_warmup_backlog_ns=nominal_warmup_backlog_ns.max(nominal_warm);')
s=swap(s,'    let cpu_accounting_qualified = warmup_backlog_ns == 0 && snapshot_late_ns <= 1_000_000;','''    let cpu_accounting_qualified=warmup_backlog_ns==0 &&
        (!is_external || cpu_sample_brackets["server_samples_available"]==true) &&
        if fence_on {
            server_before_end<=measured_start && measured_start.duration_since(snapshot_time)<=Duration::from_millis(1)
        }else{snapshot_late_ns<=1_000_000};''')
s=swap(s,'write_trace(file, &trace_records, &c)?','write_trace(file, &trace_records, &c, measured_start-nominal_start)?')
s=swap(s,'        "warmup_backlog_ns":warmup_backlog_ns,','''        "fenced":fence_on,"nominal_warmup_backlog_ns":nominal_warmup_backlog_ns,"arrival_shift_ns":(measured_start-nominal_start).as_nanos() as u64,
        "warmup_backlog_ns":warmup_backlog_ns,''')
s=swap(s,'warmup backlog is zero and process CPU snapshot <= 1ms late; retain all raw observations even when false','unfenced: no warm overlap and process snapshot <=1ms late; fence: all warm tasks drained and both CPU snapshots end before the measurement origin, process snapshot at most 1ms before it')
put(dest/'main.rs',s)
manifest=root/'acceptance/Cargo.toml'
m=manifest.read_text(encoding='utf8')
if 'name = "causal-open"' not in m:
    put(manifest,m+'\n[[bin]]\nname = "causal-open"\npath = "causal_open/main.rs"\n')

