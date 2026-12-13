# A isolated Read guard candidate

Parent product: source6e3e7b70 / producer49096232017, production-equivalent to
current PR3484d69a. Only tracking.rs and three ownership tests change product
source. New field is ManuallyDrop<Reading> with the same state representation;
active exits replace it with None before callbacks. Inline eligibility/empty
finish/drop checks avoid out-of-line work when no read is registered. Active
helpers retain the original event, pending-ticket and ownership operations.
No unsafe code, added allocation, background work, ordering change or cost
transfer is intended. Active performance must be measured, not presumed.

Three ownership tests first pass the unchanged parent: successful/failed/drop/
unwind Pending reads; callback failure ownership transfer; staged log events
and discarded keys across every exit. The initial staged fixture failed on
the parent because it omitted atomic(); it was corrected before changing
production. Candidate default tracking tests pass26/26; no-default-feature
tracking tests pass25/25. Local Clippy failed before candidate analysis because
installed clippy1.100.1 loaded rustc1.100.0 build artifacts; retain this tooling
failure and use the source CI's matched toolchain. Formatting and whitespace
checks are required before freezing.

The exact default combined ELF still contains out-of-line read/finish/drop
paths for inactive tracking. Previously examined tracking-only ELF sizes were
read6361 B / finish1974 B / Drop173 B, with read/finish prologues and stack
frames before the inactive decision. These old addresses are diagnostic;
new actual product code must be inspected before claiming elimination.

## Frozen measurement

One actual default O3/ThinLTO/CGU1/debug1 build from the same controller commit.
Runtime expected source is the immutable GitHub event SHA, recorded in the
plan and manifest; no branch-head lookup or midrun source change. Existing
main product49051992513 and parent49096232017 are byte checked. Parent/self
always invoke the same ELF path. Native must match parent byte/hash and core
source before traffic; no Native window is rerun.

276 TCP + 144 Commands =420 timed windows, six balanced rounds, unchanged
fixed-work ordinary client and sampled API driver, all raw windows retained.
The prior 228 TCP cells remain. Add GET and MGET with 16 connections/P16/64 B,
blocks20 and10 respectively; each measured connection sends TRACKING ON and
asserts TRACKINGINFO before warmup. These48 additional windows use one shared
client ELF for parent/self/candidate and no unsupported main tracking arm.
They exercise the active Read bookkeeping itself; inherited tracking_active
uses a separate OPTIN control and does not. Commands are separate from Native.

The new tracked client differs from the original only in pre-warmup setup and
read-only operation assertion. Timing/response validation are unchanged.
Ordinary cells continue using the original parent client. Client source and
ELF hashes, flags and rustc version are frozen in the plan. Setup and teardown
are outside timed fixed work; no active read work is deferred past timing.

Report all throughput, CPU/op, P99, P99.9, total/anonymous/file PSS, same-ELF AA
and every adverse sign. The predeclared >max(5%, absolute AA median offset)
and >=5/6 rule flags review risks; it does not erase smaller regressions or
turn a noisy cell into a pass. No candidate adoption before source CI, exact
product review, active controls and the complete panel. Global TCP/main and
Native varset failures remain open.

Initial frozen-source workflow49099693341 failed before any jobs because its job env used runner context. The successor only relocates A_TRACKED_CLIENT to consuming step env. No product or timed window was produced or replaced. See read-guard-workflow-failure.json.

Source f173986e CI49099694549 completed16 successes/2 conditional skips before the workflow-only correction. The next product has exactly the same src/crates/Cargo.lock trees. PR3484d69a CI49099055521 independently completed16/2.
