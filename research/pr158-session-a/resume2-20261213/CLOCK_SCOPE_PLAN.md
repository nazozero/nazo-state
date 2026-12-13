# A command-clock scope: frozen independent candidate

Parent is the accepted Read combination: PRa5f80385, measured source16899d98,
producer49101156789. Current candidate changes only command_clock.rs and
three scope tests. It keeps one lazy sample per command and restores sampled
or unsampled nested parents on normal/unwind exits. An inactive clock's
unused cached timestamp is ignored and cleared at the next command entry.
There is no new clock source, precision change, CPU checkpoint reuse, queue,
statistics change or deferred timing work.

Only the parent sample is needed when restoring an active enclosing scope.
Saved::Inactive/Active(Option<Instant>) removes the redundant saved active flag
and padding. The guard is16B rather than24B on the screened x86_64 build.
Enter/drop are inline. A prior Option<State> prototype passed the same tests
but retained unnecessary copies in its standalone compiler screen; it was not
measured or adopted. Both versions and the original are retained as small
compressed source/assembly, with no timing claim.

Three new controls passed the unchanged implementation, the first prototype
and this candidate: separate command sample freshness and ensure ownership,
sampled/unsampled nested parent restoration including unwind, top-level
unwind followed by a fresh command. Default source CI and actual release
code generation must still qualify the candidate. The small callback-based
compiler screen is not the actual server or a benchmark.

## Actual default panel

The existing producer builds the immutable event SHA with the unmodified
O3/ThinLTO/CGU1/debug1 default. Its two dependent jobs compare current main,
parent16899 and candidate on each job's host. Parent/self invoke the same
ELF file; every artifact and driver identity is frozen before traffic.
Core source and the Native binary must be exactly the parent3fd7e658 bytes
and hash. Native is not retimed if this gate passes; otherwise stop before
traffic and revise the plan explicitly.

258 TCP +144 Commands =402 fixed windows, six balanced rounds. The prior228
ordinary/history TCP windows are unchanged. A new30-window16-connection/P16
GETEX PX3600000 cell forces Engine::command_time sampling; main supports it
and participates. The shared new client changes only this operation and adds
post-timing PTTL checks. All ordinary cells use the unchanged parent client.
Both known default products already pass the new client's reply, final-value
and live-deadline oracles. Those local control timings were discarded.

Commands use the unchanged rotating single-API latency driver. Include QPS,
process CPU/op, P99/P99.9, total/anonymous/file PSS, same-ELF AA and all adverse
signs. Keep every failure/window; do not subtract AA or pool hosts. The review
flag remains >max(5%, absolute AA median offset) with >=5/6 adverse pairs,
not a universal nonregression test. Prior Read SET-tail and all other adverse
results remain, irrespective of this candidate's outcome.

No H33/H35 production change enters this experiment. H's independent native
owner totals and exact-report costs are under separate raw-data review.
Overall TCP/main acceptance remains failed. Do not adopt before actual
source CI, product identities and all402 windows are reviewed.
