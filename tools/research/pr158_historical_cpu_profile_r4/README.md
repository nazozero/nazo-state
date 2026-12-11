# R4: use the returned report path (source-only at freeze)

This revision fixes the specific R3 path error in `PerfWindow.reports`: retain the
Path returned by `Children.capture` for `stacks`, then read that returned Path.
There is no changed sampling event, frequency, privilege, duration, ACK protocol,
stop contract, header gate, report argv, quality gate, workload, driver, binary,
or process ownership behavior. The original 24 profile cells and their order are
byte-identical in plan.json. R1, R2 and R3 remain failed historical runs.

R3 public helper cd070e96958a390f2524939e2e0d703517e38836, run 48883825664,
artifact 16572064561, ZIP 823188 bytes SHA256
2cd1df0d6d6fc3d5f377116eb68cb19d54f645e82ce126cbd866aafb75b8d531.
The first baseline Native GET completed its original final-state check, and all
six report processes exited zero. The cell still failed because capture returned
work/stacks.stdout.txt while reports() tried work/profile/stacks.stdout.txt.
That does not establish a complete diagnostic run or validate the other 23 cells.

## Offline reports-method contract fixture (root executes separately)

`reports-contract-fixture.py` consumes the immutable retained R3 records and the
exact old adapter, verifies all input SHA256/size pins, and runs both entire
reports methods with recorded captures. It never starts perf or a product and
blocks subprocess Popen/run. Every capture must reproduce the exact actual argv,
order, timeout, stdout and stderr. Its returned output parent is a sibling of the
profile directory; no shadow stacks file exists in the latter. The old adapter
must fail after all six captures at that exact missing path. The new adapter must
write the original header/quality/completion results from the real sample index
and stack text. The input perf.data.gz is streamed to one exclusively created
TemporaryDirectory, size/hash verified, and shared via temporary hard links;
no large uncompressed input is stored in this source packet. The fixture output
is a separate replay receipt and never rewrites R3 evidence or accepts R3.

Run from the workspace root, after source review:

```sh
PYTHONDONTWRITEBYTECODE=1 taskset -c 8 python3 recovery/historical-cpu-profile-ci-r4/reports-contract-fixture.py --records recovery/historical-cpu-profile-ci-r3-actual/records --reference-adapter recovery/historical-cpu-profile-ci-r3/profile_adapter.py --scratch /tmp --output recovery/historical-cpu-profile-ci-r4/root-reports-contract-fixture.json
```

This offline fixture is not silently added to the measured CI schedule. Root can
run it before publishing. The existing synthetic parser fixtures and all normal
CI capability/quality gates remain unchanged. This author has only parsed source
ASTs and checked exact diffs/identities; no helper import/execution was performed.

The R3 notes below are historical provenance, not an R4 execution claim.

---

# Historical normal-CGU1 CPU attribution, R3

This is a diagnostic source kit, not a performance acceptance run. No product is built. The exact original artifact is `16550829399`, from run `48827667082`, 252,766,716 bytes, SHA256 `d9477f2337cad9da34e9f1e8c51391ade99924fcfb25aa9d99e203282f74c805`. Its source pair is main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e` and historical PR head `7b434a55b2d6718453ed5857234efed7c9eda8cb`. This does not validate current e08 or any subsequent candidate.

## Exact inherited contract

`frozen/measurement.py`, `frozen/process_metrics.py`, and `frozen/driver.rs` are byte-exact copies of the inherited global-default experiment. The original normal build manifests and all five required ELF bytes are fixed by `artifact-pins.json`. The importer verifies the whole artifact SHA, then streams only five ELFs and two small normal manifests through SHA/CRC checks. It never extracts arbitrary archive paths. Only the three binary-path values in each localized manifest change; the original manifests are also retained unchanged. Actual compiler invocations must still show O3, CGU1, debug=1 and the original ThinLTO/linker-plugin-LTO contract. No driver, Rust toolchain, feature closure, allocator, CPU specialization or product source is changed.

The six inherited Memory cases are Native GET, SET, mixed50 and queue8; TCP4 GET and SET. Key/value sizes, pipeline, ownership prefixes, four TCP clients, setup, warmup, RESP validation, final-state checks, histograms, minimum 1,000 batches and 20-second maximum are inherited. Requested duration is prospectively 4 seconds instead of 5. Two blocks alternate baseline/candidate then candidate/baseline, yielding 24 profiles and 96 nominal timed seconds. There is no AA eligibility or speedup decision. Every recorded throughput, tail, memory or CPU metric is perturbed by profiling and remains diagnostic.

## Sampling boundary and actual identity

The sole load generator is the original `measurement.run_cell`. Its original ready/run/measured/finish protocol remains intact. At its existing `process_metrics.snapshot(before=True)` call, the adapter takes the exact PID supplied by run_cell: the native driver itself, or the TCP server. TCP clients remain the original four load generators and are not sampled. The PID must still be a live direct child registered by the original Popen call. UID, PPID, group, process start ticks, executable inode/device/size/mtime and its imported ELF hash are recorded and checked. `/proc` status, maps, all observed TIDs and their affinities are retained before and after the window.

One concrete distro `perf` ELF is selected and hashed. The uname-matching installed tool is preferred; otherwise the newest installed concrete linux-tools ELF is selected once, bypassing the uname wrapper. This is selection before any attempt, not fallback after failure. Kernel/tool versions and build options are retained. Ubuntu 24.04 installs `linux-tools-generic`; the only requested privileged change is `kernel.perf_event_paranoid=1`. Product, load generator and recorder remain the normal runner UID. Failure never switches to root products, a hardware event, another stack mode, a rebuilt binary or another profiler.

Recording requests `cpu-clock:u`, 499 Hz, `--strict-freq`, `--call-graph dwarf,8192`, monotonic timestamps, inherited target threads and disabled initial events. **499 Hz is a deliberate lower-perturbation diagnostic choice than the previously discussed 997 Hz, not a measured improvement or an assertion of exact effective sample frequency.** The control pipe receives `ping`, `enable` and `disable`, each requiring its own exact five-byte `ack\n\0`. Enable occurs after all original ready messages and before the original before-snapshot/run writes. Disable occurs immediately on entry to the original after-snapshot hook, after all measured messages and before finish. These bounds include snapshot/control/Python barrier gaps and are not instruction-exact driver timing boundaries. Every command/ACK and hook boundary has realtime and monotonic timestamps.

After disable ACK and the original after-snapshot, SIGINT finalizes perf. The stop gate permits only exit 0 or the exact requested SIGINT re-raised by perf, with exactly one SIGINT, no TERM/KILL escalation, and all three complete ACK frames. That provisional stop gate is not a completed diagnostic: a finalized nonempty data header and every original report/sample/callchain check must still pass. Raw sample timestamps must fall inside enable-send to disable-ACK on the same explicit monotonic clock. Full self and inclusive reports, all source callchains, event attributes, build IDs, a sample PID/TID/time/period index, tool stdout/stderr and warnings are retained. The parser rejects empty samples, unexpected formats/events, other process IDs and out-of-window timestamps. Missing source/callchain evidence or observed lost records makes the diagnostic incomplete. Unresolved frames and the finite 8 KiB DWARF stack limit remain visible; a usable report does not prove all frames are complete. Reports can later be re-symbolized from the pinned original ELF paths/build IDs. Source lines refer to the historical commits above.

## Process ownership and failure retention

The unchanged reviewed `owned.py` starts each cell worker in a fresh process group. Original products, perf, and report utilities inherit that group; no nested session is created. The adapter records each original Popen without changing its command, environment or affinity. The original Memory driver/service cleanup is retained. Direct-child cleanup signals only an unreaped owned process, and the outer supervisor signals only its unreaped group leader. Once the leader has been reaped it checks absence only, never sends a signal to that numeric group again.

The retention adapter deliberately keeps the original temporary directory until every known child is reaped and the still-live cell leader confirms that no other member remains in its group. Only then does it call the original `archive_cell`. This changes evidence-retention timing, not payload or protocol. All raw directories remain in private storage on uncertainty. The outer supervisor also requires group absence before hashing or copying anything from a stage. A failure with proven quiescence is archived; unknown cleanup produces a receipt only, with private raw left untouched. No retry or silent downgrade is performed.

After group absence, perf.data is gzip-compressed at level 1 and fully decoded to verify original byte count/SHA before deleting only that stage's uncompressed copy. Original measurement records, logs, request, process evidence and all reports are retained. The output contains no product ELF duplicates; those remain recoverable from the exact source artifact. API authentication is confined to the fixed GitHub API origin; the signed blob request has no Authorization header, and token/redirect URL are never recorded or passed to products.

## Source validation and references

The author only parses source, checks exact copied-file/AST identities and freezes this packet locally. No helper import, perf, product, driver, compiler or live experiment is executed locally. `parser-fixtures.py` contains synthetic text cases and runs as a separate owned CI stage; its results are not kernel/perf capability evidence. Independent source review and actual CI remain separate receipts.

Primary implementation/documentation references used for the prospective control and output contract:

- [Linux perf record documentation](https://github.com/torvalds/linux/blob/master/tools/perf/Documentation/perf-record.txt): disabled start, control descriptors and ACK, software event selection and DWARF stack collection.
- [Linux perf report documentation](https://github.com/torvalds/linux/blob/master/tools/perf/Documentation/perf-report.txt): self versus children accumulation, source-line sort and complete callgraph display.
- [Linux perf script documentation](https://github.com/torvalds/linux/blob/master/tools/perf/Documentation/perf-script.txt) and [sample output implementation](https://github.com/torvalds/linux/blob/master/tools/perf/builtin-script.c): requested PID/TID/time/event/period fields, task/mapping/lost records and source stacks.

These references describe the intended mechanism. The installed tool's recorded version, real event open, ACKs and report output decide whether this particular run is usable.

## R2 control-framing correction

R1 was executed as public helper ace4ce0cb42be4e230341e1425440da63a48424f, run 48877459518 / job 150309829312. Original ELF import, tool preflight and the existing synthetic sample-parser cases completed. The first Native baseline GET reached its original ready message, but ping timed out before enable or the original run message. Perf version was 7.0.14. The driver was retired, perf finalized with SIGINT and exit 0, and the group was quiescent. R1 is a failed diagnostic and supplies no timed performance result.

Linux stable v7.0.14 defines the ACK tag as the C string "ack\n" and writes its sizeof, so the protocol sends five bytes including the terminating NUL. R1 incorrectly treated the frame as a newline-only line. A complete five-byte read does not end with newline and therefore waits until timeout; a 4+1 split could leave the NUL for the next command. R1 did not retain the received ACK bytes, so the exact chunk returned in that run is not claimed observed.

R2 recognizes only the complete five-byte frame, handles its prefixes/fragmentation, and rejects malformed or extra bytes. It retains received bytes as hex even on failure. The 15-second deadline, ping/enable/disable sequence, own-process cleanup, event, frequency, tool selection, privilege, original ELF and entire plan remain unchanged. New synthetic fixtures cover all 16 partitions of the five-byte ACK and incomplete/invalid/extra frames; they have not been executed locally.

Primary versioned sources: [v7.0.14 evlist.h](https://github.com/gregkh/linux/blob/v7.0.14/tools/perf/util/evlist.h) and [v7.0.14 evlist.c](https://github.com/gregkh/linux/blob/v7.0.14/tools/perf/util/evlist.c). The corresponding blobs match the independently fetched upstream v7.0 files. This is a protocol-framing fix, not a permission, workload, timing or acceptance change.

## R3 signal-finalization correction and file-header gate

R2 was published as `5ce7f10c04e634f4c04668bc093c43f872a2b24e` and failed run `48880550093` / job `150320643788`. This time the exact five-byte ACK succeeded for ping, enable and disable. The first baseline Native GET produced its original ready and measured messages over the requested four-second phase. Perf 7.0.14, from the recorded linux-azure 7.0.0-1020 tools path, received the helper's single SIGINT, wrote 16,849,400 bytes of perf.data, and was reaped with Python return code -2. R2 rejected that code because its gate permitted only 0. The original driver never completed finish/final checks: result remains null, the cell and workflow remain failed, and no R2 performance or successful profile result is retroactively created.

The fixed Linux stable v7.0.14 `builtin-record.c` registers `record__sig_exit` with atexit. Its signal handler records the signal and requests the drain loop to finish. The normal completion path drains events, calls `record__finish_output`, and writes the final header. At process exit, `record__sig_exit` resets the recorded signal to its default disposition and raises it again. Thus Python's precise -SIGINT return can describe normal requested finalization. It is not sufficient by itself: the same exit callback can also obscure a preceding error path.

R3 accepts only code 0 or exact -SIGINT, the one recorded SIGINT with no escalation, and the ordered ping/enable/disable controls each with a complete `61636b0a00` ACK. Every other positive or negative code, missing/extra/changed signal, missing control, reordered controls or incomplete ACK fails. Process ownership, signal timing, wait bounds, control deadline and cleanup are unchanged. The new pure stop classifier contains no process operations.

The existing perf reader only warns when the final data-size field is still zero and may try to process partial data. Therefore R3 checks the fixed 104-byte `perf_file_header` before invoking the original reports: documented version-2 magic/byte order and header length, nonzero final data size, attribute/data sections inside the actual file, and their documented non-overlap. It does not implement another perf reader or interpret sample/feature payloads. Perf's original six report commands must still exit successfully. Nonempty target samples, monotonic control bounds, source/callchain evidence and absence of observed lost records remain necessary. The final diagnostic cell cannot pass until all those gates and owned-child cleanup pass.

This author read only the first 104 uncompressed bytes of the retained R2 gzip, not a complete perf decode: header length 104, attr entry size 160, attributes at 168 for 320 bytes, data at 488 for 16,843,040 bytes. The root acquisition and retained gzip roundtrip receipt separately establish whole-file identity. These bytes support the finalization diagnosis; they do not replace the missing R2 reports or original driver finish checks. The installed Ubuntu perf ELF was not independently disassembled against the source tag.

New synthetic fixtures distinguish the two accepted stop outcomes from signal escalation, other exit codes and incomplete control histories, and reject unfinished/truncated/overlapping headers. They are source-only here, not executed locally. Original sample, stack and ACK fixtures remain unchanged. R1 and R2 failures and their original logs remain preserved.

Primary fixed sources (with exact Git blobs and selected read excerpts in `primary-source-records.json`): [v7.0.14 record](https://github.com/gregkh/linux/blob/v7.0.14/tools/perf/builtin-record.c), [header.h](https://github.com/gregkh/linux/blob/v7.0.14/tools/perf/util/header.h), [header reader/writer](https://github.com/gregkh/linux/blob/v7.0.14/tools/perf/util/header.c), and [on-disk format](https://github.com/gregkh/linux/blob/v7.0.14/tools/perf/Documentation/perf.data-file-format.txt). The fixed plan, original ELF identity, event, frequency, DWARF size, privileges, workload, timing, driver and all report commands are unchanged.
