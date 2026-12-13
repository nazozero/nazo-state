# A continuation 2 checkpoint

## Current state — 2026-12-13 11:30 UTC

- PR #158 is `a5f8038553784ae8402971987a9822de40fb2562`; main remains `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`. Open/draft, no main merge or release. Only A and H continue. A never uses H pu5/iqu, user Docker or H branches.
- Accepted lineage: tracking Scope v2 `cfade0b1`; independent H24 `b8b7a2e7` + H25 `3484d69a`; isolated Read ownership `a5f80385`. No f075/e40 package or held A experiment.
- Current measured production is source/controller `16899d982fa335e58a92044f9fd979abae4b8ff7`: src `75e65c80a9044fedb91ba505484113e3cbda616c`, crates `b4ecf83f82b5321e2a76736a40d360cfa51e3c0d`. PR production and Cargo.lock/Cargo.toml match exactly; integration-proof.json records the minimal three-path PR delta.
- Global acceptance still FAILS. Current same-host candidate/main ordinary TCP GET/SET/MGET/mix QPS -34.89/-39.40/-31.42/-36.06%, CPU +53.23/+64.91/+46.82/+56.10%. Never pool previous hosts or add independent percentages.

## Latest completed Read qualification

- Source f173986e CI49099694549 and corrected controller16899 CI49101156775 each passed16 jobs/2 conditional skips. Initial producer49099693341 failed validation before any job/traffic because runner context was placed at job env; workflow-only successor fixes it. Failure retained.
- Default producer+measurement49101156789 fully completed. All four actual ELF streams, hashes/BuildIDs and O3/ThinLTO/CGU1/debug1 checked. Server3ed3ec68, Commands176d8cd3. Native3fd7e658 is exactly the accepted parent and was not retimed.
- 276 TCP +144 Commands =420 windows, all response/final-state controls complete, zero steal. Full three-file reports replay byte-identically;352 independent metric-cell checks, roles/work/quantiles/product identities verified. Every-client TRACKING ON GET/MGET included; older separate OPTIN control remains distinct.
- `READ_GUARD_DECISION.md` and `read-guard-evidence/` retain complete small raw artifacts, receipts, CI, default manifest and actual codegen. TCP ordinary QPS +1.580/-0.372/+1.477/+1.437%, CPU -1.236/-0.134/-1.678/-1.601% versus3484-equivalent parent. Commands4 QPS +1.291/+5.741/+2.082/+2.777%; Commands1 GET/SET +3.271/+10.584%.
- Adverse: TCP SET QPS-0.372% (5/6, AA0.371%), P99.9+10.641% (4/6, AA0.143%); 4KiB QPS-0.588%/CPU+0.544%; TCP GET PSS+206 KiB, tracking-ON MGET+157.5 KiB (6/6); Commands mix PSS+177.5 KiB (5/6). Commands4 GET P99.9+10.136% with AA-19.840%; SET AA+52.612%. No blanket AA or tail pass.
- No new state/allocation/clock/synchronization/deferred work. Active exits take owners before callbacks. Parent ownership tests3/3, candidate default tracking26/26 and minimal25/25. Initial Staged fixture and local mismatched-Clippy failures are recorded; actual matched CI passed.
- A notified H via comment7671350582. PR a5f80385 CI49103863766 is newly triggered, not yet claimed passed.

## Earlier adopted evidence

- Scope v2 source9366581f/controllerc80ded80; producer49089967796,372 windows49091401174, source/controller CI16/2; PRcfade CI49094137701 also16/2. Native exacte711. `TRACKING_DROP_DECISION.md`/tracking-drop-evidence retain adverse CommandsMGET -0.83% QPS/+1.19% CPU and PSS+73..460.5 KiB.
- H24/H25 combined source6e3e7b70/controller362a4967; producer49096232017,582 windows49097718397, source/controller CI16/2; PR3484 CI49099055521 also16/2. `H24_H25_DECISION.md`, h24_h25_replay.py and both evidence directories preserve all2342 H raw rows,2064 H timing windows,648 independent H metric cells and582 A windows. Only five production files adopted, exact tree match.
- Combined TCP/parent QPS +2.34/+4.91/+9.85/+3.96%; Commands4 +21.43/+31.82/+28.38/+23.43%. Preserve NativeMGET -1.32% QPS/+1.27% CPU/+1.82% P99, every Commands PSS increase, and large P1/Native AA offsets. Combined/main Nativevarset -61.76% QPS/CPU+164.53% remains open pending H successor.
- H24 independent4KiB P99.9+8.66% and pu5 MGET/mix losses remain; H25 +32 B connection, PSS and sparse-call CPU losses remain. H25 CPU checkpoints are conservative estimates;8 us age is not an error bound. Counts, RESET and wall-time semantics are retained.

## Profiles and eliminated hypotheses

- Four combined CPU profiles49097718325 completed valid response oracles; artifact16670180451, ZIP29b6634c. Offline line decoder49101156793 ran no traffic: artifact16671320107, ZIP35fcb121, retained in combined-evidence/profile-lines.zip. GET/SET/MGET wrapper samples largely include lock operations; Probe samples include atomic updates. CPU-clock is not proof of contention/cache misses, and shares are not additive savings.
- Main and candidate parking_lot0.13.0, core0.10.0, lock_api0.5.0 and default lock features agree. Native links the server build's rlibs. DB0 is already unprefixed for ordinary keys, replication capture already gates before active setup, command clock already samples lazily. Do not reimplement these existing mechanisms.

## Held/rejected history — no unchanged reruns

- Trackingv1 598e95e3/1a6dadc9:372 correct, CI16/2; superseded byv2. ce26e317/TRACKING_DECISION retains Commands4GET -3.62% QPS/+4.30% CPU.
- H19 view23008ea4/28317b28:534 correct, CI16/2, HOLD ded943d4/VIEW_DECISION. NativeMGET gain but ordinaryTCP GET/4KiB regressions.
- Aggregate admission15d4c566/ca35a1e1:372 correct plus lifecycle/model controls, CI16/2; HOLD fa5b1fea/ADMISSION_DECISION. GETCPU+3.80%, after-control QPS-2.93%,4KiB P99+7.23%. Original SeqCst admission retained. Release-only exit loses a wake; parser-boundary retention blocks PAUSE ACK.
- Lua queueb868/thread7abb/combinedf781 HOLD: first EVAL wall+9.60/+9.17%, CPU+45.87/+38.73%; startup-through-first+2.37/+2.18%. No shifting costs to first use. First180 TCP AA failure/+94.5% same-ELF P99 remains.
- Native route871 seven-line put change:534 correct, no meaningful TCP/Commands benefit; same Native ELF1callerSET-5.56% QPS/+5.88% CPU. R4 53d5476e typed+lifecycle240 windows no TCP benefit/12PSS flags; R5c721 nojoin; C9954 D1/D2 +0.98% near AA and PSS+960..1348 KiB; Cdispatch/normalization, P5/S3/TCP26 held. Inner Probe borrowing/skip controls already held, including PING P99+8.1%.
- H81ffdc INFO not adopted. H J8/J12/J14 exact-count/continuous-reader failures, impossible111keys/155payload, LRU[2,0]→[2,2], J21 RESET2→1→0, CPUclock3481376 72/72 regressions retained. No new event queue or fixed-time counters: J27 zero duration is semantically invalid.
- Evidence1a01610c CI49093247199 failed12 missing manifest entries; repairbd4ea8b3 CI49094555435 passed16/2. Preserve sparse Git manifest mapping, never rebuild it from only present files. Full old history remains in ../resume-20261213/CHECKPOINT.md and Git.

## H and next steps

- H's independent owner-totals sourcef20c5f22 is based3484 on research/pr158-h-owner-totals-20261213. Both hosts now report Native64/65 B four-caller gains (+157.47% iqu/+62.59% pu5), with shared MGET QPS/P99 losses, pu5 single-caller mixed P99.9 increase and busy-report costs. H comment7671390002 records pu5 TCP AA47.9%, which disqualifies its small TCP differences. Full handoffafde7b5c is now recovered; independent per-cell replay is pending. Do not integrate early, modify its branch or duplicate its measurements. A's tracking-only successor leaves its Native baseline identical.
- PRa5f80385 CI49103863766 and evidence38bfa585 CI49104304741 are complete: each16passed/2skipped; final jobs are recorded in clock-scope-evidence/parent-final-ci.json. Review H's complete independent leaf and counterexamples, then qualify only the actual selected composition. Continue A's ordinary TCP shared-capability isolation; no final acceptance, main merge, new PR, release or extra session. Frozen420-window panel is complete and must not be restarted.

## Next isolated scope candidate

- ReadPRa5f80385 and evidence38bfa585 are preserved. New unadopted command-clock scope uses only the minimal enclosing sample; see CLOCK_SCOPE_PLAN.md and clock-scope-evidence. Parent/prototype/current local scope controls each3/3. Prototypev1 is retained without a performance claim; current x86_64 guard16B, old24B.
- Frozen successor panel:258 TCP +144 Commands=402, adds actual sampled-clock GETEX with post-timing deadline oracle; source/controller use the immutable event SHA. Native must exactly match parent3fd7e658 before traffic and is not retimed. No H production change in this source.
- H33 handoffafde7b5c is now available; all22 small files218,870B recovered at the exact Git blobs. Both1,038-row archives verify byte-preserving framing and original hashes. Independent per-cell review remains underway; H35 3c89f71e is a separate dependent increment and unqualified pendingpu5/CI.
