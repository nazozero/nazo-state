# A: borrowed embedded argv candidate

The independent leaf changes `EmbeddedConnection.command` after its existing
count, per-argument and cumulative payload checks. It borrows the caller's
argument slice for synchronous execution instead of building a byte Vec and a
span Vec. The shared `Args` remains Copy and keeps the original `from_spans`
signature. TCP framed and inline decoders still construct span views. No unsafe
code, new synchronization, dependency or background resource is introduced.

## Frozen source and status

- Base: `7b434a55b2d6718453ed5857234efed7c9eda8cb`.
- Common oracle: local `57fb5112a4db4709e7601510b5d2fa81938912c5`,
  remote `bddf4079aabdc9f911df988015fdfb7616d5151f`.
- Product: local `be6efe08a46081fbc8036c253b42e29df410a2d9`,
  remote `715723c649e9ed4dd9a0b5acd8e07ce69fff661a`.
- The product descends directly from the common oracle. `pair.json` pins both
  remote commit/tree identities and the byte-identical common inputs.
- At registration: static review, rustfmt and source-manifest checks only.
  No local Rust build, server execution, layout result or performance result.
  The candidate is not adopted into PR #158.

The runtime total for `command` is argv payload bytes; the `request` limit also
includes RESP headers. Both exact boundaries remain distinct. Validation still
precedes the closed-connection check. Deferred work continues to take ownership
through the existing transaction, blocking, storage and Lua mechanisms.

## Dedicated correctness and layout gate

The four cells are full/minimal features by O0/O3. Optimized here explicitly
means O3, LTO off, CGU128 and no debug info; O0 also has no debug info. Neither
configuration is the default release profile. Each cell builds both immutable
arms in separate fresh target directories, verifies actual Cargo profiles and
actual first-party rustc flags, discovers the real test ELF, lists its roster,
and executes each exact named test. A zero-test, ignored or missing result fails.

Both arms execute the same 10 full-feature or 9 minimal-feature tests. They
cover binary and empty arguments, independent command/request stores, session
selection, native persistence, buffer mutation/free after queuing MULTI, nested
Lua calls and queued Lua scripts, exact argc/per-argument/aggregate boundaries,
RESP2/3 and inline/typed normalization. Binary, transaction and full-feature Lua
cases each run Command/Request x RESP2/3 x Memory/Write/Sync. Memory recreates its
runtime; Write uses its durability barrier before reopening; Sync reopens under
its existing synchronous guarantee. The gate does not claim a crash/power-loss
experiment. Limits run on Memory because they precede storage dispatch.

Common span tests preserve get/len/skip/tail semantics, lazy invalid-span
evaluation, advance-before-panic behavior, nth/last skipping, Clone and
ExactSizeIterator. They print real Args, Option<Args> and iterator sizes and
alignments. The candidate adds one direct borrowed-constructor test, and one
full-feature Search-envelope skip test. These are explicitly candidate-only;
the parent has no fabricated constructor. A successful run executes 82 exact
Rust tests across all four cells, plus 24 full-feature public protocol cases.

Full cells additionally build and identify the real service ELF and run the
unchanged `diagnostics.observations` oracle over TCP, RESP2/3 and all three
storage modes. This includes ordinary buffered commands and actual CPU/counter
observations. It is semantic evidence, not a throughput or latency benchmark.

Every phase and test is atomically checkpointed before and after execution.
Original stdout/stderr, compiler commands, source checks, executable hashes,
exact commands and observations remain in the CI artifact. Public protocol
cases retain permanent server logs and state directories. A failure keeps the
completed rows and the current incomplete row. The file manifest hashes those
original artifacts; it does not embed ELF bodies or duplicate source archives.
Small Python controls test parser drift, zero-test rejection, case completeness,
profile isolation and failure retention without invoking Rust or a service.

The research branch is `research/pr158-a-borrowed-argv-20261211`. Its `ci.yml`
push exclusion avoids launching unrelated duplicate heavy jobs and is confined
to this tool commit; it does not belong to the product leaf or PR required CI.

## Counterexamples and adoption still required

An enum can enlarge Args or consume its pointer niche and enlarge Option<Args>.
Even equal measured sizes do not prove equal cost: span get/len/next now select
a variant. A fold consumer selects once, but the previous Map over a slice
iterator had TrustedLen/try_fold specialization that this safe iterator does
not reproduce. TCP paths can therefore regress while embedded argv improves.

Do not infer performance from source allocation count, symbols, these O0/O3
times or an isolated embedded speedup. The next gate uses the frozen default
ThinLTO/CGU1 runner, full features, actual embedded argv and borrowed request,
TCP ordinary/RESP3, Lua and persistence paths, total CPU, throughput, P99 and
memory. Include pipeline and broad-argument cases that expose tag branches and
iterator specialization. Any layout growth or performance regression remains
an explicit counterexample until resolved or the candidate is rejected.
