# Boundary gate and matrix runner static review

Reviewed by the hardware/prototype agent. This is an independent review of
the root-authored runners and contracts; the agent authored the candidate
crate, whose separate source review belongs to another reviewer.
**No runner, test, build, benchmark or old campaign was executed here.**

## Scope and identity

Read `scripts/run_boundary_checks.py`, `scripts/run_boundary_matrix.py`,
`BOUNDARY-EXECUTION.md`, `BOUNDARY-MEASUREMENT.md`, and the actual boundary
CLI/output definitions. The two reviewed runner SHA-256 values are:

- Gate: `b7247b8f5478a8eed569913153fa7f09cbac7e82ab17c71ec4b8f600429cf1d1`.
- Matrix: `7ac839af4497baf1bf6d8f8e4b51c3ae446e27050d2076110610a9df1a72e8cc`.

Candidate Rust remained frozen throughout this review:

- `boundary/src/lib.rs`: `d2d4bc743b2ea0b226ca4ce43040675a496762cdfaf752f7cae0f31dc290b350`.
- `boundary/src/main.rs`: `823acd5252f7161fd08cf7685be18ea2bf3df48e210c3b6246fcfc671ef103b5`.

## Gate scope

The gate addresses only `boundary/Cargo.toml`, uses Rust 1.100.0, and
records formatting, new-package tests, strict all-target Clippy and release
build outcomes. The `dynamic` path dependency must be compiled as a
dependency into the new target directory; its historical test campaign is
not invoked. Source hashes cover both crates' `.rs`, `.toml`, `.lock`
files outside target directories, plus the gate helper. Before/after
comparison and per-command output/error receipts are retained. Existing
gate evidence is refused. The command limit is 60 seconds.

The gate's release-file selection matches exactly the new executable name.
The matrix requires the gate to have passed, validates every gate source
digest and the corresponding executable digest, and adds its own source
to the before/after source map. Thus the library monomorphizations used by
the controls are bound to the inspected source as well as the candidate.
Markdown contracts and review text are publication/checkpoint artifacts,
not part of the runner's executable-source hash map.

## CLI and finite plan

The command vector has precisely the executable's ten arguments:

```text
MODE VARIANT ROWS COLS FAMILY PARAM OPS POINT_PERCENT CHURN_PERCENT SEED
```

All names match the implemented strings: `boundary-eager`,
`boundary-reference`, `boundary-tree`; `grid`, `subtree`, `interval`,
`irregular`. Rows and columns are both 128. Parameters are within family
bounds, and every point/churn sum is at most 100. The seven cases include
constant and zero H, a supplied subtree, cyclic numeric-label intervals,
irregular parity, pure point and frequent-churn controls.

| Planned quantity | Independent static calculation |
| --- | ---: |
| Throughput rows | 7 cases x 3 variants x 5 seeds = 105 |
| Latency rows | 4 cases x 3 variants x 3 seeds = 36 |
| Total rows | 141 |
| Matched input triples | 7 x 5 + 4 x 3 = 47 |
| Summary groups | 7 x 3 + 4 x 3 = 33 |
| Latency observations | 36 x 65,536 = 2,359,296 |

Throughput uses 16,384 operations per row. Order is deterministically
shuffled within mode/seed. Processes are sequential, each limited to
60 seconds. The code does not invoke either earlier matrix. These plan
counts and limits agree with the contract and final summary assertions.

## Validation of every measured row

Each JSON row must echo all planned inputs, including `family` and
`parameter`, and have the expected sample count. The five mutation counts
must sum to operations. Unknown BTree-node bytes, allocator calls, cycles
and cache misses must remain null.

Matched triples compare exactly the common observation/final digests,
request counts, start/end key counts, current-incidence counts and all
initial/maximum/final tree-boundary statistics. These field names exist
in the executable output. The runner correctly does not require equality
of representation-specific `parity_members` or maximum parity degree:
eager indexes actual odd columns per row, reference indexes H XOR J by
column, and tree indexes derivatives by column.

Summary cardinalities require five repetitions per throughput group and
three per latency group. Per-run percentile summaries are explicitly
reported as medians/ranges of quantiles, not pooled latency percentiles.

## Provenance, failures and limits

The matrix refuses existing JSONL/provenance/summary artifacts. It records
the source commit, executed source checkpoint, compiler version, exact
plan, starting time and completed row count. Nonzero processes retain
stdout/stderr; exceptions and partial progress are saved. Final provenance
records source/binary identity before and after, output digests and logical
affinity. Logical affinity is narrowed, read back and restored; physical
exclusivity is not asserted.

The earlier cycles-probe receipt is referenced by path and digest and
copied as explicitly prior evidence. There is no new PMU measurement. The
contracts retain clock overhead, expected-state/trace/topology residency,
setup and teardown limits, unknown allocator/BTree bytes, bounded native
churn and fixed-tree geometry limitations.

One documentation precision was sent to the root: the payload type and
record **field types** are shared, but the private `Entry<V>` Rust types
in the two crates are distinct. No source change or test replay is needed
for that wording. Subject to that clarification, no blocking runner,
CLI, field-matching, source-provenance or finite-plan issue was found.

This receipt is a static audit. Gate success, the real optimized ELF paths
and measured outcomes require their separate, subsequent evidence.
