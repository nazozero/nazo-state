# CPU cost diagnostic: read-only review and bounded next step

Status: plan only. No build, benchmark, strace, perf probe, or profile was run
for this review. The formal campaign remains unchanged and retains the shared
timing lock across each complete run.

## Evidence already available

This review inspected the four `cp-read-*-r0` records in
`results/checkpoint.jsonl`. The read snapshot was 148,097 bytes with SHA-256
`16831b1ebd07a2866d9bda31241aacc426b99acac1ffb6d79ee6cf870d26ed05`;
the file is append-only during the campaign, so its final hash will differ.
These are **one repeat**, not a stable comparison or a causal CPU attribution.
The `100` in these names means a **100 ms checkpoint interval**, not 100k TPS.
All four runs completed 300,000 measured requests at 50k/s over six seconds.

| r0 measurement | Parent, no CP | Candidate, no CP | Parent, CP 100 ms | Candidate, CP 100 ms |
|---|---:|---:|---:|---:|
| Calling-thread cohort CPU, µs/completed op | 15.707057 | 15.115403 | 15.754423 | 18.821723 |
| Worker cohort CPU, seconds | 4.712117 | 4.534621 | 4.305810 | 5.000743 |
| Background cohort CPU, seconds | 0 | 0 | 0.420517 | 0.645774 |
| Worker voluntary context switches | 247,709 | 259,882 | 224,940 | 236,068 |
| Worker involuntary context switches | 23 | 20 | 27 | 26 |
| Arrival P99, milliseconds | 1.397759 | 0.945663 | 60.424191 | 16.465919 |
| Arrival P99.9, milliseconds | 4.947967 | 13.377535 | 85.393407 | 61.800447 |

For the CP pair the measured total CPU increase is **0.920190 seconds,
19.47%**. Workers contribute 0.694933 seconds (75.52% of the delta); the
checkpoint thread contributes 0.225257 seconds (24.48%). Both run exactly
**60 measured checkpoints**. Background CPU per measured checkpoint is
7.008617 ms for parent and 10.762900 ms for candidate, a 53.57% increase.
That observation prevents explaining the entire delta as extra foreground
sleep calls alone.

Worker voluntary switches increase 4.95%, whereas worker CPU increases
16.14%. A voluntary switch is not a sleep-syscall counter: it can include
blocking on locks or I/O, and not every syscall causes a switch. Dividing
extra CPU by extra switches would not establish a syscall cost. Foreground
minor/major faults are zero for both CP runs. Checkpoint threads have 90/89
minor faults and zero major faults. These counts do not establish an
allocation/coherence explanation either.

The CP elapsed totals are 709.932461 ms parent and 794.111561 ms candidate;
maxima are 91.211442 and 126.228003 ms. Candidate's longer checkpoint and
larger CPU coexist with shorter read tails. They must be reported together.
The no-CP candidate is lower in CPU in this repeat, while its no-CP P99.9 is
worse. Neither the general read path nor the shared environment can be assigned
blame from this one pair. Complete the already-frozen repeats first.

## What the source establishes

`DurableStore::checkpoint` changes the shard guards from exclusive writers
to upgradable readers. Record enumeration, operation construction,
`postcard::to_stdvec`, journal replacement/synchronization and local cleanup
remain. `DurableStore::read` and its health check are unchanged in source.
Candidate readers may execute while checkpoint serializes. This establishes
changed concurrency, not identical executed instructions or identical CPU time.

The harness's `wait_until` performs a sleep only when its next absolute arrival
is still in the future. A caller already behind its fixed schedule executes
backlogged operations without that sleep. Consequently a version that stops
blocking readers can spend more CPU on pacing, wakeups and repeated clock
queries even with exactly the same request count. This is a **testable
hypothesis**, not a measured explanation. Ordinary runtime work, shared-lock
coherence, serialization locality and host scheduling can also change.

The cohort CPU field sums actual worker and explicit background thread CPU
intervals. It includes their pacing and bookkeeping, does not rescale away
queueing, and excludes controller aggregation. For this read-only pair no
foreground group-commit attribution is involved. The raw process snapshots,
brackets and warmup overhang remain separate evidence. One cannot relabel a
measured whole-path CPU increase as free merely by calling it harness overhead.

## Minimum additional diagnostic: two profiles, after the campaign

Run **one parent and one candidate** with the identical CP-read configuration,
using the exact existing ELFs. Start with two, not four: the formal matrix
already includes repeated no-CP controls, and the immediate missing fact is
which call paths consume the extra running CPU during the CP pair.

Use software `task-clock` sampling, 199 Hz, and DWARF callchains with a 4 KiB
stack dump. The existing ELFs have debuginfo level 1 but were not built with
forced frame pointers; using `--call-graph fp` would risk broken chains. Do
**not** run `benchmarks/scripts/profile.sh`: it rebuilds a different benchmark
with different flags and therefore does not profile these fixed binaries.

The environment receipt proves a software counting-event open, not successful
sampling or usable callchains. Preserve failure/unsupported output if recording
is unavailable. Do not change perf security settings or elevate permissions.
If only user-mode sampling is permitted, a separately declared user-only
diagnostic can locate user work but cannot settle kernel pacing CPU; do not
silently relabel it as a complete profile.

The commands below are a proposed manual diagnostic, **not executed here**.
Use fresh directories. The normal four read workers remain on CPUs 0–3 and
the checkpoint thread on CPU 4. Pin the profiler/controller to CPU 8; the
profiled child is explicitly restored to the campaign's CPUs 0–7. This does
not establish physical exclusivity. Require at least 512 MiB free before each
run and process/discard the first temporary perf data only after decoding and
recording its integrity receipt, before starting the second.

```sh
diag_perf=/workspace/scratch/f24e11454917/toolchain/packages/usr/bin/perf
diag_libs=/workspace/scratch/f24e11454917/toolchain/packages/usr/lib/x86_64-linux-gnu
diag_bins=/workspace/scratch/965aacf9dd1f/bin
diag_root=/workspace/scratch/965aacf9dd1f/profile-work/tail-cpu
mkdir -p "$diag_root"

# Repeat this block once with diag_variant=candidate after preserving
# the parent's bounded reports and receipt. mkdir rejects a reused run.
diag_variant=parent
diag_run="$diag_root/$diag_variant"
mkdir "$diag_run"

flock -x /tmp/nazo-state-round5-timing.lock \
  timeout --signal=TERM --kill-after=2s 58s \
  taskset -c 8 env LD_LIBRARY_PATH="$diag_libs" PERF_CONFIG=/dev/null "$diag_perf" record \
  --event task-clock --freq 199 --call-graph dwarf,4096 \
  --no-buildid-cache --output "$diag_run/perf.data" -- \
  taskset -c 0-7 "$diag_bins/$diag_variant" \
  --engine nazo-durable --work read --keys 8192 --value-bytes 256 \
  --shards 256 --workers 4 --rate 50000 \
  --warmup-ms 1000 --duration-ms 6000 --checkpoint-ms 100 \
  --spin-ns 0 --worker-cpus 0,1,2,3 --background-cpu 4 \
  --durable-dir "$diag_run/embedded" \
  > "$diag_run/run.json" 2> "$diag_run/record.stderr"
diag_exit=$?
```

The timeout excludes waiting for the shared lock. Its TERM/KILL interval is
bounded to 60 seconds per owned profile; a timeout is an incomplete diagnostic,
not a result to retry or summarize selectively. The observed unprofiled CP-read
invocations took approximately 12.88–13.76 seconds including preload and
teardown. All setup, profiling and child teardown remain inside the lock.
Before/after ELF hashes must match `results/build.json`:

- Parent: `a35b63fd2946fab186f7d0c8bfe19095b396ca9ea473cee3eaab5678c208c4d8`.
- Candidate: `54d037ea11ab3ad0009bb0869167ec2b1774991c2c628dc0b65c15abda93f212`.

## Decode by thread and source path; do not use whole-process percentages

Preload performs 8,192 synchronous writes on the main thread, and final full
verification/teardown also happen there. A whole-invocation profile dominated
by these stages cannot explain the measured read cohort.

Useful decoding commands are:

```sh
env LD_LIBRARY_PATH="$diag_libs" PERF_CONFIG=/dev/null "$diag_perf" report \
  --input "$diag_run/perf.data" --stdio --header --no-children \
  --show-nr-samples --sort pid,dso,symbol --percent-limit 0.5 \
  > "$diag_run/report.txt"

env LD_LIBRARY_PATH="$diag_libs" PERF_CONFIG=/dev/null "$diag_perf" script \
  --input "$diag_run/perf.data" \
  --fields comm,pid,tid,time,event,period,ip,sym,dso
```

Stream the latter into a bounded aggregation; do not retain an unrestricted
text dump. Identify and **exclude the profiled child's main TID** from the
worker/checkpoint profile. Identify its four reader TIDs and checkpoint TID
using their actual stacks/recorded thread identities, not names guessed from
the ELF. Sampling data include the one-second warmup on those threads; they
therefore cover 350,000 read requests and 69 scheduled checkpoints over the
whole thread lifetime, rather than exactly the 300,000/60 formal cohort.
Do not multiply these profile fractions by the measured cohort CPU and label
the products exact. This diagnostic is distinct from the formal timing data.

Partition exclusive sample periods, retaining unresolved frames explicitly:

| Thread group | Source classes to inspect | What a change would support |
|---|---|---|
| Reader TIDs | `wait_until`, `std::thread::sleep`, clock query and syscall paths | Pacing/clock/wakeup CPU contribution |
| Reader TIDs | `DurableStore::read`, `Store::read`, shard lock, hash lookup, full-payload comparison | Engine/API work or synchronization contribution |
| Reader TIDs | HDR recording, trace selection, result bookkeeping | Other measurement/driver contribution |
| Checkpoint TID | shard guard acquisition/release, record traversal, operation Vec, postcard, buffer cleanup | Checkpoint CPU contribution |
| Checkpoint TID | journal encode/write/sync and kernel paths | Actual running kernel/I/O submission contribution, not blocked I/O wall time |

Use **exclusive** IP/sample-period attribution for totals to avoid double
counting caller and callee inclusive stacks. Preserve callchains to establish
which operation owns a sample. Sum event periods, rather than assuming every
frequency-mode sample has an identical weight. Keep both sample counts and
period sums; a tiny checkpoint sample set cannot support a precise percentage.
If unwinding is unusable, flat IPs may still locate a coarse function, but
unattributed work stays unknown. Do not rebuild the ELF to obtain a cleaner
profile and present it as the same executable.

### Interpretation and stop rules

- Extra worker samples in pacing/kernel wakeup paths support a pacing share of
  the cost. They do not erase the reported whole-path CPU increase.
- Extra checkpoint serialization/read-path periods support concurrent-work
  interference as a broad location. Software sampling cannot distinguish extra
  instructions from stalled running cycles, cache coherence, cache misses or
  frequency differences without hardware counters/controlled hardware.
- A sample in `clock_nanosleep` is not a sleep-call count. Existing voluntary
  switches are not such counts either. Installed `strace -f -c` would change
  syscall latency, queue buildup and subsequent pacing decisions; its call
  counts cannot be substituted for counts from the untraced formal runs.
- Two profiles can identify dominant CPU locations or remain inconclusive.
  They cannot by themselves establish stable causal CPU differences. Do not
  add runs merely to make a favorable account emerge.
- Add a parent/candidate **no-CP profile pair** only if the first two valid
  profiles locate a material difference in ordinary read/driver code but cannot
  distinguish a baseline executable/layout difference from CP interaction.
  That specific ambiguity justifies four profiles. It does not justify a new
  broad load matrix, spinning pacer, rebuild, or production change.

Keep a small receipt with command, exit code, ELF/perf hashes, event/mode,
sampling frequency, perf.data byte size/SHA, lost records, successful decode,
main/reader/checkpoint TID classification, complete per-group sample counts and
weighted periods, unresolved counts, and the top source classes. Retain the
bounded text summary and the profile's JSON result in the research package.
The temporary raw perf data need not enter git and may be removed only after
the receipt and summary have been independently checked. The original formal
rows and all adverse CPU results remain untouched.

**Current decision:** the observed r0 read-tail improvement comes with a real
measured CPU tradeoff under this complete harness. Its cause is not yet resolved.
Do not claim it meets the no-significant-CPU-increase performance criterion.


## Reviewed executor details

`../profile_checkpoint.py` implements the same two fixed-ELF CP-read profiles.
Run it only after the formal campaign has ended:

```sh
python research/tail-stability/profile_checkpoint.py
```

The executor checks for at least 512 MiB free **before each run**. Unlike the
manual example's decode/delete sequence, it retains both raw recordings under
`/workspace/scratch/965aacf9dd1f/profile-work/tail-cpu/` for later review; it does
not decode or delete the first recording between runs. Small receipts and valid
harness JSON documents go to `research/tail-stability/results/profiles/`.
Existing output/work directories are rejected. An interrupted run remains in
the inventory. If complete owned-child teardown cannot be verified, the
executor records the failure and does not launch the next profile.

The private library path is applied to the profiler. The target restores the
caller's original `LD_LIBRARY_PATH` (or unsets it if originally absent), whereas
the manual shell example above passes the profiler's private libraries through
to the target. Both the actual command and this environment distinction are
recorded in the receipt. No sampling setting or benchmark input changes.

**Thread filtering is not measurement-window filtering.** The full worker-TID
profile includes thread startup/affinity setup, construction and zeroing of its
HDR `bins` before the ready barrier, barrier overhead, the 50,000 total warmup
requests, the 300,000 total measured requests, return-value bookkeeping, local
`Arc` release and runtime thread cleanup. The checkpoint TID likewise includes
startup, all 69 scheduled events (9 warmup and 60 measured), event bookkeeping,
return-value construction and thread cleanup. The harness's calling-thread
cohort snapshots exclude initial `bins` construction, warmup calling intervals
and work after the final RUSAGE_THREAD sample.

The returned worker `bins` and checkpoint `events` move to the main thread;
their later aggregation/destruction, the 8,192 preload writes, final payload
validation and engine destruction are not worker/checkpoint work. Excluding
the main TID removes these main-thread phases, but cannot remove worker setup,
warmup or return cleanup. Keep those source classes separate from the engine
in decoding. Do not multiply full-lifetime profile percentages by cohort CPU
and present the products as exact measured-phase CPU attribution.


**Execution status: BLOCKED_PENDING_COORDINATED_HARDWARE_STATE.** This executor
has not been run. Its source/AST review is not successful profiling or empirical
cleanup evidence. The original campaign controller is not observable in the
current process namespace, while the shared timing lock remains held. No
profile may start until the campaign's owned-process state and coordinated
hardware availability are resolved. Keep this plan and the static executor as
reproducibility artifacts, not evidence for a CPU attribution.
