# #75 bounded durable execution: original experiment plan

Completed. The tested candidate is archived as `bounded-execution.patch`; the accepted service defaults remain unchanged. New evidence and the retention decision are in README.md and TABLES.md.

Parent `49d1cd59afd024985e770cdaa101c49a762d3615`; unchanged core `af3f425c13d345e168eddb91dec60ee53baee237`. Rust 1.100.0, Edition 2024.

Hypothesis: bounded independent public DurableStore calls can naturally share a sync and release the network reactor from storage waits. Strict connection execution order means only one in-flight command per connection. Same-key or overlapping EXISTS commands have exact byte-key admission dependencies. Completion releases a reservation only after the public API returns; each reply belongs to its own result. No speculative publication or ACK. A worker cannot cancel a submitted core call. A disconnected in-flight command may commit without ACK.

The single-connection same-key Pipeline64 case is an explicit negative control: each existing public update holds its shard lock across sync and publication. Merely adding executors cannot combine this dependency chain. Do not silently replace independent commands with a new transaction or weaken sync-before-publish.

Four executor slots; one bounded mailbox each; completion mailbox capacity four; eventfd wake. All storage commands and periodic sweep use these slots, so the reactor never enters a core lock. No internal core route or altered hash. Memory-only service remains on the parent reactor. Requests retain the existing per-connection frame/output limits; only admitted work is copied. Unfinished KV/WAL growth remains outside a total-memory or disk cap claim. Worker exhaustion and same-shard collateral waits remain possible and must be reported.

Inherited evidence, not merged candidates:

- S `a44e9bf7e0cc8ba3868e9f1e16c1641f5fa53c5a`: issued tickets still hold affected shards; waiting writers can block reads. Local checkpoint has a generic duplicate-deserialization counterexample; no checkpoint changes here.
- P `6c154ff275eb61f4565e7fc0dcac5618cbddcfaa`: distinct keys can share a shard. Exact-key independence does not prove independent core locks; no cache/NUMA attribution without observations.
- T `acb895ce081212c2472530c398c61a5205a628b4`: ordinary precise deadlines remain authoritative; speculative TTL metadata optimization not adopted. Sweep costs and reclamation must not be hidden or starved.

Required targeted checks: same-ELF inline/one-worker/four-worker; single/shared/independent keys; fixed command counts and real fdatasync counts; balanced rounds; open victim arrivals plus writer pressure; controlled real-sync hold proving no early ACK or dependent read; concurrent integer-return permutation; conditional TTL; multi-key EXISTS admission; half-close, reset, slot reuse, backpressure, failed sync and reopen. Production adoption is conditional on these results, no main merge.
