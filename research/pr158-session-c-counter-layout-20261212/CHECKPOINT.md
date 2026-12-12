# Session C: Counter layout leaf

- Baseline: `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`.
- Branch: `research/pr158-session-c-counter-layout-20261212`.
- Status: **unvalidated candidate**, no service performance or acceptance claim.
- Production delta: private `diagnostics::Counter` uses `#[repr(C)]`; field
  declarations, atomic operations/order, stripe and bucket counts are unchanged.
  Independent of C effects ownership and A accounting/owner/tick studies.
- Rust 1.100.0 standalone original-declaration probe observed default offsets
  histogram=0, calls=256, nanos=264; repr(C) calls=0, histogram=32. Both size=288,
  alignment=8, and 16-stripe type storage=4,608 bytes. Original hot updates are
  actual locked operations; see `layout-evidence.json`. This is a layout
  observation, not service-ELF profiling or a throughput experiment.
- At a 64-byte cache line, adjacent default-layout stripes can share a line
  between scalar updates and low histogram buckets. repr(C) removes that
  hot-address overlap for buckets 0..24 across 8-byte-aligned base residues;
  bucket 25 and above can still overlap. No all-bucket isolation claim. The
  formal runner must record actual cache-line topology and observed layouts.
- Alternate align(64) would make the type 320 bytes (+11.11%); not selected.
- Exact e08 full default service build exceeded this shared host's available
  memory (A comment 7639589370). Do not retry locally or lower the profile.
- Next: same isolated runner, exact default service build, common AA and
  independently balanced AB against e08 for GET/SET/MGET/mixed, P1/P16,
  RESP2/3, single/multiple connections; server/client CPU, P99 and memory.
  Preserve all non-wins; A alone decides final integration.
- Coordination: https://github.com/nazozero/nazo-state/pull/158#issuecomment-7640013381
