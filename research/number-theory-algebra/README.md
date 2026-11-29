# Independent number-theory and algebra research

This is an active, unmerged research track, not a production engine change.
Start with [RESUME.md](RESUME.md) and [JOURNAL.md](JOURNAL.md).

The goal is a substantially original computable data structure or algorithm
that improves equivalent state-store semantics. A famous theorem name, an
asymptotic bound, a proof checked by a kernel, or a favorable restricted timing
alone does not establish that result. Each transition must be justified:

mathematical source → constructive model → algorithm → scoped proof → cost
analysis → implementation → counterexamples → controlled hardware evidence.

All research uses Rust 1.100.0 and Edition 2024. Prefer safe stable Rust and
native borrowed data, minimal mechanisms and deferred work only when its full
eventual cost is accounted for. No main merge without independent review.
