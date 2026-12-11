// Included into the frozen common bind_tests module only by the research overlay.
// No product code or runtime ownership API is modified by this fixture.
static FULL_ENTERED: AtomicUsize = AtomicUsize::new(0);
static FULL_COMPLETED: AtomicUsize = AtomicUsize::new(0);
static FULL_TIDS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
struct FullFirstUseSource {
    store: Memory,
    entered_gate: Arc<Gate>,
    completed_gate: Arc<Gate>,
}
impl EngineSource for FullFirstUseSource {
    type View<'a>
        = Memory
    where
        Self: 'a;
    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        let slot = FULL_ENTERED.fetch_add(1, Ordering::AcqRel);
        assert!(
            slot < 4,
            "this fixture declares exactly four engine callbacks"
        );
        // SAFETY: gettid has no pointer arguments and this fixture is Linux-only.
        let tid = unsafe { libc::syscall(libc::SYS_gettid) };
        assert!(tid > 0);
        FULL_TIDS[slot].store(tid as usize, Ordering::Release);
        self.entered_gate.wait();
        let result = run(&self.store);
        FULL_COMPLETED.fetch_add(1, Ordering::AcqRel);
        self.completed_gate.wait();
        result
    }
}
fn full_first_use_tid_exists(tid: usize) -> bool {
    assert!(tid > 0);
    let mut path = [0_u8; 64];
    let prefix = b"/proc/self/task/";
    path[..prefix.len()].copy_from_slice(prefix);
    let mut digits = [0_u8; 20];
    let mut at = digits.len();
    let mut value = tid;
    while value != 0 {
        at -= 1;
        digits[at] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    let digits = &digits[at..];
    path[prefix.len()..prefix.len() + digits.len()].copy_from_slice(digits);
    // SAFETY: the fixed stack path is NUL-terminated throughout this call.
    let status = unsafe { libc::access(path.as_ptr().cast(), libc::F_OK) };
    if status == 0 {
        true
    } else {
        assert_eq!(
            io::Error::last_os_error().raw_os_error(),
            Some(libc::ENOENT)
        );
        false
    }
}
struct FullMeterStop(bool);
impl Drop for FullMeterStop {
    fn drop(&mut self) {
        if self.0 {
            if let Some(raw) = super::first_use_meter::finish() {
                // Preserve an incomplete prefix on an assertion/unwind. Worker
                // completion is deliberately not claimed; outer guards still
                // release both gates. Serialization is after epoch closure.
                let storage = super::first_use_meter::instrumentation_storage();
                let trace = super::first_use_meter::take_trace();
                let event = serde_json::json!({
                    "schema": "session-g.ts-bind.private-error-task-allocation-abort.v1",
                        "scope": "incomplete private TS.MGET arity-error task prefix; not valid-query or cross-node first use",
                    "complete": false, "worker_exit_verified": false,
                    "raw_at_abort": raw, "panicking": std::thread::panicking(),
                    "instrumentation_storage": storage, "raw_trace": trace,
                    "storage_scope": "bookkeeping payload/capacity only; excludes TLS runtime, stacks, pages and allocator internals"
                });
                if let Ok(text) = serde_json::to_string(&event) {
                    let mut stderr = std::io::stderr().lock();
                    let _ = std::io::Write::write_all(&mut stderr, b"TS_BIND_ALL_THREADS_ABORT ");
                    let _ = std::io::Write::write_all(&mut stderr, text.as_bytes());
                    let _ = std::io::Write::write_all(&mut stderr, b"\n");
                }
            }
        }
    }
}
#[test]
fn full_first_use_all_thread_allocation_lifecycle() {
    assert!(std::path::Path::new("/proc/self/task").is_dir());
    assert_eq!(FULL_ENTERED.load(Ordering::Acquire), 0);
    assert_eq!(FULL_COMPLETED.load(Ordering::Acquire), 0);
    // Observation gates and consumer buffers predate the epoch; product
    // construction, bind, dispatch, worker work and owner teardown do not.
    let entry = Gate::new(false);
    let complete = Gate::new(false);
    let _release_entry = Release(entry.clone());
    let _release_complete = Release(complete.clone());
    let mut outputs: [Vec<u8>; 4] = std::array::from_fn(|_| Vec::with_capacity(128));
    let mut pending: [Option<Pending>; 4] = std::array::from_fn(|_| None);
    let start = super::first_use_meter::begin().expect("fresh valid ledger and exactly one epoch");
    let mut stop = FullMeterStop(true);
    let db = Arc::new(FullFirstUseSource {
        store: Memory::new(1),
        entered_gate: entry.clone(),
        completed_gate: complete.clone(),
    });
    let shared = shared();
    let client = Record::new(9601);
    let source_owner = Arc::downgrade(&db);
    let settings_owner = Arc::downgrade(&shared);
    let coordinator_owner = Arc::downgrade(&shared.timeseries);
    let bytes = shared.timeseries.bytes.clone();
    let constructed = super::first_use_meter::snapshot();
    bind(&db, &shared).unwrap();
    assert!(shared.timeseries.queue.lock().unwrap().is_none());
    let bound = super::first_use_meter::snapshot();
    for slot in &mut pending {
        *slot = Some(dispatch(&shared, &client).unwrap());
    }
    wait_for(|| {
        FULL_ENTERED.load(Ordering::Acquire) == 4
            && FULL_TIDS.iter().all(|x| x.load(Ordering::Acquire) != 0)
    });
    let tids: [usize; 4] = std::array::from_fn(|index| FULL_TIDS[index].load(Ordering::Acquire));
    for index in 0..4 {
        assert!(full_first_use_tid_exists(tids[index]));
        assert!(!tids[..index].contains(&tids[index]));
    }
    assert_eq!(bytes.load(Ordering::Acquire), 4 * reserved());
    let queue_ready = super::first_use_meter::snapshot();
    entry.release();
    wait_for(|| FULL_COMPLETED.load(Ordering::Acquire) == 4);
    for item in &pending {
        let response = item.as_ref().unwrap().reply.lock().unwrap();
        assert_eq!(response.as_deref(), Some(ARITY));
    }
    // All four original task callbacks completed their genuine arity-error path.
    // Each Task/source frame stays live behind the second gate for this snapshot.
    assert_eq!(bytes.load(Ordering::Acquire), 4 * reserved());
    let query_initialized = super::first_use_meter::snapshot();
    complete.release();
    for index in 0..4 {
        wait_for(|| pending[index].as_mut().unwrap().poll(&mut outputs[index]));
        assert_eq!(outputs[index], ARITY);
        drop(pending[index].take());
    }
    wait_for(|| {
        bytes.load(Ordering::Acquire) == 0
            && Arc::strong_count(&bytes) == 2
            && Arc::strong_count(&db) == 1
            && Arc::strong_count(&shared) == 1
    });
    let delivered = super::first_use_meter::snapshot();
    drop(db);
    drop(shared);
    drop(client);
    wait_for(|| {
        source_owner.upgrade().is_none()
            && settings_owner.upgrade().is_none()
            && coordinator_owner.upgrade().is_none()
    });
    // Observer Weak handles themselves retain control blocks.
    drop(source_owner);
    drop(settings_owner);
    drop(coordinator_owner);
    wait_for(|| tids.iter().all(|&tid| !full_first_use_tid_exists(tid)));
    wait_for(|| bytes.load(Ordering::Acquire) == 0 && Arc::strong_count(&bytes) == 1);
    drop(bytes);
    let stopped = super::first_use_meter::finish().unwrap();
    stop.0 = false;
    let phases = [
        start,
        constructed,
        bound,
        queue_ready,
        query_initialized,
        delivered,
        stopped,
    ];
    let instrument_valid = phases.iter().all(|phase| phase.errors == 0);
    let storage = super::first_use_meter::instrumentation_storage();
    let trace =
        super::first_use_meter::take_trace().expect("preallocated complete trace container");
    // Formatting is after the epoch; never suppress bind/query/teardown work.
    let _observer = super::first_use_meter::Observer::enter();
    let receiver = super::session_g_actual_receiver_layout();
    let report = serde_json::json!({
        "schema": "session-g.ts-bind.private-error-task-allocation-fixture.v1",
        "scope": "four private TS.MGET arity-error tasks: queue/executor startup and shutdown with instrumented Rust requests/lineage; not valid-query, cross-node first use or uninstrumented performance",
        "allocator_system_layouts_unchanged": true,
        "instrumentation_storage": storage,
        "storage_scope": "bookkeeping payload/capacity only; excludes TLS runtime, thread stacks, pages and allocator internals",
        "instrument_ledger_capacity": super::first_use_meter::capacity(),
        "instrument_valid": instrument_valid,
        "raw_trace": trace,
        "worker_tids": tids, "worker_tids_absent_after_stop": true,
        "engine_callbacks_entered": 4, "private_error_task_callbacks_completed": 4,
        "semantic_oracle": "four actual TS.MGET wrong-arity replies; private queue activation, not valid-query endpoint throughput",
        "coordinator_size": size_of::<Coordinator>(), "coordinator_alignment": align_of::<Coordinator>(),
        "parent_coordinator_model_size": size_of::<ParentLayout>(),
        "waiters_size": size_of::<Waiters>(), "waiters_alignment": align_of::<Waiters>(),
        "receiver_payload_size": receiver.0, "receiver_payload_alignment": receiver.1,
        "phases": [
            {"name":"before-runtime-construction", "raw":start},
            {"name":"runtime-constructed", "raw":constructed},
            {"name":"bound-no-queue", "raw":bound},
            {"name":"four-workers-at-entry-gate", "raw":queue_ready},
            {"name":"four-private-error-task-callbacks-complete-retained", "raw":query_initialized},
            {"name":"replies-delivered-tasks-released", "raw":delivered},
            {"name":"owners-dropped-four-worker-tids-gone", "raw":stopped}
        ],
        "candidate_accepted": false,
        "residual_policy": "report residual lineage; do not automatically call residual storage a leak",
        "peak_policy": "logical requested-byte peak in the instrumented schedule, not unmodified physical peak"
    });
    println!(
        "TS_BIND_ALL_THREADS {}",
        serde_json::to_string(&report).unwrap()
    );
    assert!(
        instrument_valid,
        "allocator metadata/trace failure invalidates this evidence"
    );
    assert_eq!(FULL_ENTERED.load(Ordering::Acquire), 4);
    assert_eq!(FULL_COMPLETED.load(Ordering::Acquire), 4);
}
