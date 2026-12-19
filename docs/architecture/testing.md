# Test ownership

Use these paths relative to each Cargo package. Keep production files in `src/` free of
new test bodies, inline test modules, fixtures and test-only imports.

- Put private tests in `tests/unit/<owner>.rs`. Mount them from their owner with
  `#[cfg(test)]`, a relative `#[path = "..."]` and a module declaration ending in a
  semicolon. Resolve the path from the declaring module. Keep private APIs private.
- Put reusable fixtures and harnesses in `tests/support/`. Exercise the production
  implementation and use independent expected values.
- Use `tests/*.rs` for externally observable contracts, protocol behavior and recovery.
  Avoid registering the same private tests as integration binaries.

The static gate has no test exceptions. When moving an owner, preserve test names,
assertions, ignored cases and feature coverage. File length alone is never a reason to
move code.

## SPSC fault injection

Keep the test-only scheduling point in [lanes](../../crates/nazo-state/src/commit/lanes.rs) between ticket
reservation and slot publication. Move the driver and assertions with the tests. A later
ready lane must never advance confirmation past a missing ticket. Exercise resume, bounded
backpressure, failure fencing and reopen with fixed WAL inputs. Use explicit synchronization,
bounded waits and cleanup that releases stalled workers even on assertion failure.
Do not replace a scheduling point with sleeps or expose it through a production API.
