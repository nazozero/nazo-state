# Session E: standalone Search-off build closure

The first shared handoff run (`48765452712`, research `11d6568b`) built and
linked the full-feature library/driver on both exact product sources
`393594989443cff933cd15f32743ec270824f2c1` and
`02aa9828e274bd9276964c7a92989f77fd08aaff`. Both then failed while compiling
the actual reduced service. No admission oracle or handoff phase executed.
Raw artifacts and diagnostic hashes are recorded in `receipt.json`; the
unchanged compiler excerpts are retained alongside it.

This independent follow-up fixes the three concrete compilation causes:

1. `Cluster::trim` explicitly collects a `Vec`. The Search-off scope admission
   takes a slice; without the annotation that earlier call constrained type
   inference to an unsized slice before the owned transaction result.
2. The service directly requests the `std` feature of its existing `getrandom`
   dependency. Its existing `io::Error::other(getrandom::Error)` conversion
   requires that trait implementation. An incidental Search dependency used
   to supply the feature. No dependency version or RNG implementation changes.
3. The Search-only replication `DropIndex` variant, producer, matching arm,
   and test snapshot arm use the same service Search cfg as their existing
   `drop_frame` consumer. Generic command/effect ownership and raw afterimage
   replication remain available. No error swallowing or replacement stub is
   introduced.

The four-file common patch is deliberately separable from the raw catalog
ownership and expired-scope changes. The next shared-oracle run must give this
same prerequisite patch to both source roles and identify the resulting exact
commits; it must not relabel either patched source as the original commit.
The first run remains a build counterexample, not a runtime semantic result.

Focused formatting, whitespace checks, and source-manifest checks run locally.
New compilation, functional suites, and cross-process Write/Sync handoff remain
subject to actual execution. The inherited full reduced-service CI gates are
kept intact. Session A owns integration; session F has been notified of the
adjacent Cluster/Replication cfg changes.
