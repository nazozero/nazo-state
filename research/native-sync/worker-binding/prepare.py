#!/usr/bin/env python3
"""Add a runtime-only worker route to the frozen four-WAL candidate."""
from pathlib import Path
import sys

root = Path(sys.argv[1])
p = root/"src/partitioned_commit.rs"
s = p.read_text()
edits = [
    ("use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};", """use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

// Each live caller pays this RMW once. Neither key ownership nor persisted
// sequencing depends on the worker mapping after a process restart.
static NEXT_WORKER: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static WORKER_LANE: usize = NEXT_WORKER.fetch_add(1, Ordering::Relaxed) % LANES;
}"""),
    ("    control: Mutex<ParallelJournal>,", "    worker_route: bool,\n    control: Mutex<ParallelJournal>,"),
    ("            control: Mutex::new(control),", """            worker_route: std::env::var("NAZO_STUDY_WAL_ROUTE").as_deref() == Ok("worker"),
            control: Mutex::new(control),"""),
    ("        let lane = &self.lanes[shard % LANES];", """        let index = if self.worker_route {
            WORKER_LANE.with(|lane| *lane)
        } else {
            shard % LANES
        };
        let lane = &self.lanes[index];"""),
]
for a,b in edits:
    assert s.count(a)==1, a
    s=s.replace(a,b)
p.write_text(s)

# Only on the isolated harness. No callback, frame, or operation changes.
p = root/"research/parallel-batched/main.rs"
s = p.read_text()
anchors = [
    ("fn main() {", '''fn route_study_marker() -> Option<unsafe extern "C" fn(libc::c_int)> {
    let ptr = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"native_cnext_probe".as_ptr()) };
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(libc::c_int)>(ptr) })
    }
}

fn main() {'''),
    ("        let cpu_start = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);",
     "        let observer = route_study_marker();\n        if let Some(observer) = observer { unsafe { observer(1) }; }\n        let cpu_start = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);"),
    ("        let cpu_end = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);",
     "        let cpu_end = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);\n        if let Some(observer) = observer { unsafe { observer(0) }; }"),
]
for a,b in anchors:
    assert s.count(a)==1, a
    s=s.replace(a,b)
p.write_text(s)

