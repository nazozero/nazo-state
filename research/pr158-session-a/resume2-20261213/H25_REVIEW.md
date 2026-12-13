# A review of H's independent embedded CPU checkpoint

Reviewed source `85f0e73ca8d2d9b8517109306fc73fd0652ac825`, whose only parent is
`e7113e8e0fff408132b3a7f42cb4c810bd3e5b3b`. Production changes are exactly
embedded.rs, diagnostics.rs and diagnostics/cpu.rs; the remaining changed
file is the source manifest. No f075 Binding/counter/INFO change is present.
This is an alternative to e40, not an additional layer on top of it.

## Actual diagnostic contract

A independently read [Redis 8.12.0 slowlog.c](https://github.com/redis/redis/blob/8.12.0/src/slowlog.c),
especially slowlogMeasureCpu, slowlogReportOffCpu and SLOWLOG HELP. Its CPU
field is an upper-bound estimate. The main thread can use an earlier CPU
checkpoint, and detection uses the conservative off-CPU lower bound. Thus
CPU-field equality between independent timings is not the compatibility
contract. Accurate command/error counts and RESET remain separate requirements.

H25 order was checked directly: admission completes, a maintenance Instant
is obtained, cpu_at samples or reuses a same-thread checkpoint, maintenance
and pressure checks run, and only then Probe::start measures the command.
The end sample is still taken after that measured command. The sample window
therefore encloses the measured interval; moving the sample after admission
does not move it after Probe::start.

For a common end sample and a monotone cumulative CPU counter, an older start
can only increase the estimated CPU delta. Clamping it to the measured wall
duration gives a conservative upper estimate; subtracting that estimate gives
a conservative off-CPU lower bound. Earlier off-CPU time is not simply added
to the command. The existing OS accounting granularity still limits accuracy.
Eight microseconds limits checkpoint age, not CPU-time error. The previously
reported 1,003 us start difference and near-threshold classification changes
remain material evidence and are not erased by this contract analysis.

The cache belongs to one connection and validates the actual caller ThreadId;
clock reversal, observed tracking-off state, sample failure or thread change
prevents reuse. Other platforms retain a fresh sample. Scope restoration,
Probe duration/admission, command/error counters, RESET code and TCP sampling
are unchanged. H reports +32 B per embedded connection, no Native Store field.

## Status

Source contract review is acceptable as a conservative estimate, not as exact
CPU measurement. This does not approve a blanket precision reduction or loss
of exact counts. Source CI 49091616118 passed 16 jobs with 2 conditional skips.
A has now independently replayed H25's 1,224 timing windows and recorded
adverse results, controls and product-receipt limits in H24_H25_DECISION.md.
The independent increment is qualified for a combined default-product check;
no f075-based gain or earlier experiment is substituted for it.
