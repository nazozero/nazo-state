# Dynamic native executable and runner review

Independent inspection by the hardware/prototype agent of the existing
R4a executable and R5 runner. **No rebuild, test, benchmark or old campaign
replay was run during this review.** The Rust source was left unchanged.

## Executable identity and method

- Source checkpoint: R4a
  `776823096460a516dda7bf772a87530c858134ce`.
- Executable: `dynamic/target/release/nazo-state-issue24-dynamic`.
- SHA-256, unchanged after inspection:
  `efd003f0f3ab7ff550190e04906436e5ecf608883000be1425b5b39dfd393805`.
- `file`: real ELF 64-bit LSB PIE, x86-64, dynamically linked, with debug
  information, not stripped. BuildID:
  `23dbaf4dd53381b9e28f8a5ec3df083ae6f332c3`.

The following commands inspect that executable, with `BIN` replaced by
its path above. Selected address ranges keep the receipt reproducible
without including full disassembly.

```sh
file BIN
sha256sum BIN
nm -n -C BIN
objdump -R BIN
objdump -d -C --no-show-raw-insn --start-address=0x18820 --stop-address=0x19200 BIN
objdump -d -C --no-show-raw-insn --start-address=0x19550 --stop-address=0x19730 BIN
objdump -d -C --no-show-raw-insn --start-address=0x1db50 --stop-address=0x23cd0 BIN
objdump -d -C --no-show-raw-insn --start-address=0x24a80 --stop-address=0x24f10 BIN
objdump -d -C --no-show-raw-insn --start-address=0x260b0 --stop-address=0x26340 BIN
sha256sum BIN
```

Addresses below are linked ELF virtual offsets, before the runtime PIE
base. The relevant `Operation::apply` monomorphizations are eager at
`0x18820` and factored at `0x18e50`; the actual Rust main is `0x1db50`.
Relocations resolve GOT `0x66e70` to `Instant::now` at `0x391f0`, and
`0x66e78` to `Instant::elapsed` at `0x39200`.

## Actual timed loops

| Path | Timer start | Operation call | Loop back edge | Timer end |
| --- | --- | --- | --- | --- |
| Eager throughput | `0x1f5ac` | `0x1f694 -> 0x18820` | `0x1f6c2 -> 0x1f620` | `0x1f6d7` |
| Factored throughput | `0x20909` | `0x209f1 -> 0x18e50` | `0x20a1c -> 0x20980` | `0x20a31` |
| Eager latency, one operation | `0x1fc64` | `0x1fccd -> 0x18820` | surrounding sample loop | `0x1fcdd` |
| Factored latency, one operation | `0x20fc4` | `0x2102d -> 0x18e50` | surrounding sample loop | `0x2103d` |

Throughput loops load the current 64-byte request from the trace, pass
the mutable state address, call the operation body, and combine its return
value into the accumulated checksum before the back edge. Post-timer
checksum comparisons remain at `0x1f6f6` and `0x20a50`. These are the
measurement paths, separate from untimed expected-state replay and warmup.
The same actual state-operation bodies execute in latency mode.

## Retained native accesses and different maintenance

**Native key reads.** Both operation bodies call the same HashMap getter
at `0x19550` (eager call `0x18cb8`, factored `0x190f5`). The getter retains
the deterministic hash arithmetic, control-byte memory load at `0x196bb`,
SIMD control comparison, full 64-bit key equality at `0x196e5`, and probe
back edge `0x19719 -> 0x196b8`. This is an actual native-key lookup, not an
array-index replacement. Returned record residual and row-tag reads
remain at `0x18cda`/`0x18cde` and `0x19117`/`0x1911b`; payload-pointer and
payload-ID dereferences remain at `0x18ce2`/`0x18ce5` and
`0x1911f`/`0x19122`.

**Point writes.** Both call the same mutable HashMap lookup at `0x199b0`
(calls `0x18860`, `0x18e90`), then write the selected column summary and
entry residual (`0x188a3`/`0x188a7`, `0x18ed3`/`0x18ed7`). The compiler
has retained point mutation and the associated summary repair.

**Eager feedback.** The source column is loaded at `0x188e4`; the selected
row tag is changed by a memory XOR at `0x188f2`. For a nonzero delta the
per-row BTreeSet of actual odd columns is traversed, with node and child
loads starting at `0x18940`. Each selected column summary receives a
memory XOR at `0x18aa5`; `0x18ab4 -> 0x18940` continues the traversal.
The empty-set and zero-delta exits remain. The baseline does not scan all
records or all absent columns.

**Factored feedback.** It first calls the actual column reconstruction
at `0x18ef9 -> 0x24a80`, then computes the masked, biased delta and XORs
the selected tag and stored image at `0x18f15` and `0x18f19`. There is no
eager column-summary traversal after those stores. Reconstruction still
costs work: `Factored::column` reads residual summary and image at
`0x24ac3`–`0x24acb`, walks current exception-tree nodes, reads each selected
tag at `0x24c61`, and loops at `0x24c74 -> 0x24af0`. The subsequent
column query calls the same reconstruction at `0x19162`. High-degree
exceptions therefore retain real read/traversal costs inside timing.

**Churn and payload ownership.** Factored insertion calls the native
HashMap entry routine at `0x24d2d -> 0x23cd0`, calls the allocator at
`0x24d80` through GOT `0x66e00`, stores the payload ID into the returned
allocation at `0x24d8f`, and stores the complete key, payload pointer,
labels and residual at `0x24dec`–`0x24e04`. It repairs the summary and
calls parity toggle at `0x24e39`/`0x24e59`. Removal calls the real HashMap
remove at `0x18f34 -> 0x19730`, repairs the residual summary at `0x18f67`,
toggles membership at `0x18f84`, reads the removed payload ID at
`0x18f8a`, and calls deallocation at `0x18fa4`. Eager removal similarly
retains its map call, summary repair, membership toggle and deallocation.
Relabel paths retain mutable lookup, two membership toggles and new
record-label/residual stores. Allocation and ownership work has not been
removed from the measured native operations.

GOT `0x66dc8` resolves to the library parity toggle at `0x260b0`, not
the separate untimed instrumentation helper at `0x232a0`. The library
toggle performs actual tree-key comparisons at `0x26120`, node-child
loads, removal via `0x26237` or `0x262e8`, cardinality writes, and an
empty-tree allocation branch at `0x26295`. GOT `0x66dd0` resolves to
`__rust_dealloc` at `0x24fc0`. These paths connect native membership and
payload costs to the operation bodies used by the timers.

This establishes retained memory work and the stated maintenance
difference in the inspected optimized executable. It supplies no dynamic
instruction counts, allocation census, cache/cycle evidence, physical
isolation claim or universal performance conclusion. Ordinary memory XOR
is not atomic. Hashing, tree traversal, branches, bounds checks and request
copies remain costs; their timing belongs to the separate matrix.

## R5 runner and contract static audit

Read-only review of `scripts/run_dynamic_matrix.py`, its imported
`scripts/run_dynamic_checks.py`, and `DYNAMIC-MEASUREMENT.md` found no
blocking source issue. No runner was executed during this audit.

Reviewed SHA-256 values:

- Matrix runner: `9ea067b75089af3e14f331bdf66ec1f2fa98862aeaf8a5e3b41e9789240be256`.
- Gate helper: `3a13ca5286866581e3971befeecadfc0c1b0ffa04761de102de81e1ef6e1287d`.
- Measurement contract: `8b617d4c400d975c2739ae4f8ae1813f9ac03d444af347aae880e6421dc69a0d`.

Eight cases, two variants and five seeds yield 80 throughput rows at
16,384 operations each. Four cases, two variants and three seeds yield
24 latency rows at 65,536 samples each: 1,572,864 latency observations,
104 total rows, 24 summary groups and 52 matched input groups. The pure
point, heavy churn and initial-degree-64 negative cases are present.
Order is deterministically randomized within each mode/seed, and each
process is serial with a 60-second timeout.

Before execution the runner checks the successful dynamic gate receipt,
all its source hashes and the exact eligible executable hash. Its own
source hash is added to the before/after source map. Rust source/config/
lockfiles and the gate helper are covered; the Markdown contract is
bound by the source checkpoint and the explicit hash above. Logical CPU
affinity is narrowed, read back and recorded. The earlier cycles probe
receipt is referenced by hash and copied as prior evidence; there is no
new counter measurement or assertion of physical CPU exclusivity.

Each emitted row is checked against its complete planned inputs and
sample count. Mutation-request counts must sum to operations; unknown
allocator/BTree byte/PMU quantities must remain null. Matched variants
must have identical observation and final-state digests, request counts,
initial/maximum/final exception statistics, and entry counts. Summary
group counts enforce five throughput or three latency repetitions.
Quantiles are reported as summaries of per-run quantiles, never pooled
quantiles. Existing output files are refused; exceptions and completed
row count are retained; source/binary/output hashes and affinity are
checked or recorded in the final provenance path.

The runner launches only the frozen dynamic executable and reads the
old scalar provenance solely for the explicitly attributed probe. It does
not rebuild either crate or replay the scalar campaign. The documented
bounded churn pool, restricted labels, retained common working sets,
setup/teardown boundary, clock overhead and unknown container overhead
remain material limits of the forthcoming evidence.
