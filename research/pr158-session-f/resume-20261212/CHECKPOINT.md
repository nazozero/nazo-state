# Session F checkpoint — 2026-12-12

## Frozen state and decisions

- Latest observed main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; PR #158: `bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68` (UNPAUSE fix over320c490e, retains F FULLRESYNC). Open/draft. At02:58UTC, head CI34success/2skipped/1running/1failure; Redis compare48920368978 fails step29 (client pause/expiry admission). One log read returned Transport closed; failure cause not inferred. A owns integration; F does not merge or open a PR.
- Inherited closed research and original counterexamples remain at evidence checkpoint `e2761ec6deb4a4fad84d97494afbd2f5f17cfdd8`: feature/API modularity, cluster health/update/admission, automatic promotion, Sentinel timeout/incarnation and unused-capability performance. Auto-promotion integrated `d3493173`, CI48824801077 passed. Do not repeat these studies or overwrite their adverse tail/resource observations.

| Leaf | Exact public SHA / pair | Decision and actual scope | Evidence here |
|---|---|---|---|
| Receiver shutdown baseline | `e26a002ed7924a652546b7f32c619375ade291e0` | 4positive/3specified original shutdown failures; no full-owner pass | inherited shutdown-o0.json/.log |
| FULLRESYNC admission | `aca6bdb53ac2167894e7fb37ccae42582c77e28b` → `87d8f43210c72ba2df48f388221360455f16ebe1` | Adopted by A at320c490e; O0/O3 pairs, failed-SAVE resume and module regressions passed | inherited fullsync.json/.log |
| Private Weak binding | `d6e4b28af9b36d8576ea9b018c0b5840d79f1f0e` → `89d475f5fd22fb0b4e6111f8de79199f0c3e9668` | HOLD: O0 parent10/candidate10 and34/82 regressions pass; allocations2→0, Follower184→176B; both retain4/280B, frozen zero-live gate fails. O3 not run | inherited weak-o0-evidence.json, weak-ownership.json; study0694b26d |
| True receiver ownership | `c03e8ed2148d5fcc4240bb0d7134eb9cb3360284` | 7exact pass/O0; normal completed-handle Vec accumulation remains HOLD | receiver-registry.json/.log |
| Terminal wake | `7805e166dfe85ae1257cd0b13029263f0959d784` → `06826451ecb948aea0bcb07d46102777c94af63d` | 4specified parent failures /7candidate positives,0timeouts; ordinary wake unchanged | terminal-wake.json/.log |
| Configure Record retention | `5c57e00a749834806b69dba590bc5bc2270104b4` → `1a73614e3c3ac84886140fc779fb05b7fd727465` | 2specified parent failures /2candidate passes,O0; take→as_ref retains target after ordinary wake panic | configure-record.json/.log |
| Sentinel terminal owner | `85a30ce4b1da2fc81a45568b740a4a4c814553c7` | Original12exact/23outer/8child pass in sentinel/O0 and all/O3; later payload-order blind spot below, so85a alone is insufficient | sentinel-lifecycle.json/.log |
| Sentinel payload correction | `3990a9236c8ab3d3885eebe5b6901f154c61769a` → `d0e03838e42fae601d0c86b2172c8c4696b759e4` | Parent specified ordering failure after real cleanup; candidate1exact+24outer/8child pass,sentinel/O0,0timeouts. Scripts cleanup and terminal publication precede arbitrary payload Drop | sentinel-payload.json/.log |
| Cluster terminal owner | `b4e779a4f0fdb5a4788778093f10d19e49deca68` → `370df30ce9d53362145e9ba7799b08877d260970` | b4:9exact pass/group83pass1fail.370d:11exact/group86pass,0timeouts; preserves old same-instance retry oracle and irreversible concurrent stop. Normal dynamic handle growth HOLD | cluster-lifecycle-first and cluster-lifecycle-retry.json/.log |
| FAILOVER terminal owner | `23d02a2d9a5b23e3b597b70618a2d3e6b20db421` → `16f0c2ea39db056bdefb1d0b7919db1021921213` | 23d unexecuted/rejected for early payload Drop.16f:8exact/group12pass,O0,0timeouts; all native joins precede payload Drop. Normal completed-handle growth HOLD | failover-lifecycle.json/.log |
| Local cleanup-state composition | `8874856a7386eeb42de824a9d43b354db39e2417` | 4in-process exact+FAILOVER group16pass,0timeouts; original private cleanup extracted unchanged. No network protocol-loop/Native reopen claim | cleanup-state.json/.log |
| A fixed Failover stop/cleanup counterexample | `9d3c7670ff6a80608994f88696addc40981cf8e3` on `d761c5ad` | New pure-state exact confirms specified failure after fixture cleanup: exit101/one failed/0timeouts. Stop overwrites SWITCHING and suppresses already-determined error rollback; A product fix pending | fixed-failover-cleanup.json/.log |
| Backlog | b266f875→03faf3de | HOLD: CI48826275819 completed96AA/0AB; twoSync AA quality failures. No rerun for green | reused `dfbc0c1057a0d00a58182e1854f9e8b52d3a4f01` |

## Shared lifecycle: precise remaining boundaries

- A public witness `9a50f1e` distinguishes Running/Exited/Unknown/WrongOwner. Native CI48923064486 (study4bb06649) independently checked: GNU/proc/macOS/Windows4 jobs all success. Inherit prior local5/5 and GNU3/3; no rerun. Only Exited permits standard join.
- A outer-owner003e7c4 minimal6/6 public serve/first Native reopen is inherited (7642013971), not validation of these full-feature leaves. Shared cold reaper is now public `36833583baa3147f37a2c96b219f9c68a8eae96e`, source/tests exact localab9 with12/12. Both F leaves use those unchanged bytes; no duplicate scheduler/probe. Contract7643475335: provisional original handle/ID, child inline capture before body; lazy weak registration and first activation, health activation before every dynamic spawn; Weak<Waiters> access, no new notifier.
- Minimum dependency: service admission fence/drain → Failover.request_stop → optional nonpermanent receiver revoke → Failover.join → Follower.request_stop → Follower.join_receivers. Original SWITCHING error cleanup must still be allowed to clear the target. Successful SWITCHING retains it; terminal stop is not ABORT. Cluster synchronous callers also require A drain.
- Panic payload destruction occurs outside all owner/work gates after native joins. A concurrent sticky Err is not an arbitrary-payload destruction or Native-reopen barrier. External Sentinel/Cluster Arc retains its separate configuration FileLock.
- Real protocol-error combination was interrupted by platform safety checking before any compile/test or commit. It remains unaccepted. Frozen input leaves are retained; the isolated in-process cleanup-state alternative above has passed. It is not a replacement claim for the unexecuted network case. The interrupted draft is not an integration candidate.

## Next actions

1. Receiver (base8874856a, nazo-state-f-receiver-reap) and Cluster (base370df30c, nazo-state-f-cluster-native-reclaim) are implementing real normal-period reaping using A shared source. Source not frozen/executed yet; remove old parallel owner paths at wiring. No body before successful capture, no per-generation channel, ID until actual join, immediate fault seal, terminal-only payload destruction. Cluster rollback clears STOP only; FAULT is monotonic.
2. A fixed Failover source `d761c5ad9529f9e4d0351a5d01f1831509f69bd3` has inherited13/13, but new same-source stop/cleanup negative above must be fixed using the frozen common oracle. Do not extend F old Vec owner. Requested terminal order in7643618147: producers quiet → Failover actual join → existing Follower/Cluster request_stop → Reaper stop/join → module actual joins, so normal late notify cannot create a false fault. Await A confirmation/fix.
3. A integrates accepted leaves, establishes full-feature public serve stop/join and first Native reopen, and runs the exact final-head gates. Weak/backlog stay HOLD; old election/performance studies are reused.

## Evidence discipline

- Local actual tests: Linux, Rust1.100.0, CPU6–8/jobs2, shared heavy lock inode265119. O0/O3 here are correctness/resource checks, not default-release performance claims. All reported exact/group deadlines are process-level; known Sentinel wrapper children have no separate child deadline.
- Original compile/preflight failures, specified parent negatives and nested-reader false records are retained. Source-bound independent Sentinel audits preserve input hashes; newest audit rejects11 malformed-input/timeout controls without rerunning product tests.
- Publish from native Git blobs directly between tools; verify full tree equality and fetch back. No archive/context transfer. Only completed F Cargo caches were reclaimed; raw logs, sources and all measured ELF hashes remain. No third-party workspace/cache was touched.
