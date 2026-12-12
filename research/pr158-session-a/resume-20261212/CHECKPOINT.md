# PR #158 · Session A checkpoint

Updated 2026-12-12 UTC. Main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; PR before this integration `320c490e56b1dcd6e3acc495cada24bfa1208755`. Remains draft, unmerged. Default release acceptance is **NOT complete**.

## Adopted and current integration

- G TimeSeries routing fence `a0979111a021489014550549fb1177ed83d55637` is in PR.
- F FULLRESYNC admission `aca6bdb53ac2167894e7fb37ccae42582c77e28b` → `87d8f43210c72ba2df48f388221360455f16ebe1` is in PR320. Original all/O0 and replication/O3 parent/candidate controls remain evidence. PR CI [48916221174](https://github.com/nazozero/nazo-state/actions/runs/48916221174): 19/19 success; comparison48916221217 success. Ordinary CI CGU128 is not default CGU1 performance acceptance.
- This candidate integrates the **measured combination** A tracking `5b9f46e14e538c6ce63a7c202962dde2a0a1a2c1` + H short-command report reuse `8e3162018c4b263cd759663ec7ed82811cc1d5f8` + H diagnostic cold split `79a98d44c00dd423989b4c3387250e570eefda28`, and A common controls `be399348fc25a5041a51b5aee1afe8209c765aca`. The product source matches H joined; test-only additions do not imply a new measured performance gain.
- H [frozen report and receipt](https://github.com/nazozero/nazo-state/tree/e0e4fabf5d71f6211129dcd18eabcd41d2b195e2/research/pr158-session-h): joined default ELF SHA256 `a59fe7baa99130d0fdd93d233601d2a51b1b3cdf0772155928ba8932386a170f`; GET/SET/MGET4/80:20 throughput vs PR +6.95/−0.12/+4.39/+4.77%, CPU −6.68/−0.94/−3.41/−6.06%, batch P99 −5.54/−1.71/−3.46/−4.81%. SET has no stable gain. Full ordinary TCP still 44–56% below main. H-only is not the combined gain. Storage338969e and slim are not integrated; their adverse controls remain in the report. Final integration correctness gates pending.

## Closed or held performance research — do not repeat

| Leaf | Decision and existing evidence |
|---|---|
| A tracking451ca27d alone | HOLD as an isolated universal improvement. Default48905304730: Memory20/22 AA, API5/6. TCP4 small gains do not overcome incomplete AA/native adverse cells. H's exact combined default result is separate evidence. |
| A Registry tick36d060c7 / common8adf6251 | HOLD. Same run: Memory21/22 AA, API5/6; TCP4 GET−0.52%, SET+0.96%. This is not core access::seconds. |
| A stats owner6d9285af / common56a5a44c | HOLD. Default48906312842: Memory20/22 AA, API6/6; registered Record +8 bytes, request Sync−2.61%, native queue8192−2.86%; no broad Pareto win. |
| C effectsd7553f34 / Counterdd01a199 | HOLD. Dual-arch48911012971, finala11cfce6; ARM adverse cases and client saturation retained. x86 exit2 is GET AA0.933573, not an execution failure. |
| C MGET5b8d62b0 / gatef12aa59d | REJECT this round. Default48915725586: 12/12 AA,192 windows, each ELF8 semantic gates. Four MGET CPU ratios adverse, P99 adverse; mixed50 P99+26.355%. Existing artifact16593011767; do not download/recompute again. |
| D on-demandc75287c8 / commonf7ca6758 | HOLD. Final89cdb8b3, default48854468538/audit48903074435. One fewer idle thread does not erase ordinary path/activation/memory counterexamples. |
| Older A CPU348, Probef0e, accounting4d75, reply9015, admissionR3, completion4b02, worker80aa, ZeroR454b5 | No new adoption. Keep original AA/sample boundaries. ZeroR4 default48902017618 completed; numeric adoption conclusion still needs locating. Thread-CPU48845285324 only partial-AA; not proof that CPU backend is slower. |
| B/E/G other candidates | Existing accepted B/E and G HLL/TopK remain. Rejected or unverified search/vector/TS packed/TWA/Cow candidates stay out. |

## Lifecycle source and actual gates — not yet integrated

- Independent fixed Failover owner public `d761c5ad9529f9e4d0351a5d01f1831509f69bd3`, exact tree `37018190d59aa8718a5771bee0311a4f7fb9e7e9` = local1175528e. All/O0 **13/13**, zero timeout. Source has one worker/one pending task; original lock tests unchanged. Research source is public; no default performance claim.
- Current combined owner local `3ac585cf0f0873455f774f2dccdeeb540d58886c`, tree `e0275ed8c27fe198b0a64911886d928902f9d218`, `/workspace/scratch/4d4e8a4886fb/lifecycle-integration`. Contains bounded Queue, Lua terminal registration, Shutdown, Persistence, Failover and outer runtime ownership. Payloads survive all actual joins and terminal state publication before lock-free destruction.
- Actual **distinct** O0 gates: all822c4c1f39/39; Failover11713/13; combined minimale25016/16; combined Lua-onlyc9b11/11. These are not one head's combined test count. Latest full-feature runtime has NOT compiled/validated.
- Local original receipts: `/workspace/scratch/4d4e8a4886fb/lifecycle-o0-build-failover117-all-r1.json`, `lifecycle-o0-build-lifecycle-e250-minimal-r1.json`, `lifecycle-o0-build-lifecycle-c9b-lua-r1.json`. ENOSPC and Lua-only initial cfg failure are retained. Exact source/ELF binding is in each receipt; no re-archive.
- Required order: Lua fence/client close → gate-only drain → Failover stop and nonterminal Follower revoke → leave all producer/Source scopes → actual Failover join → permanent Follower stop/join. F's blocked network-failure experiment was not executed; ordinary in-process state/cleanup verification remains pending.
- F receiverc03e8ed2 and Cluster370df30c actual ownership controls are correctness-only; normal-period retired-resource boundedness remains HOLD. Sentinel85a30ce needs d0e03838 payload correction and its new gate. Do not substitute terminal-only cleanup for normal-period reclamation.

## Shared native exit witness

- Public proc/Mac/Windows source00684902; independent libc-only CI [48919254676](https://github.com/nazozero/nazo-state/actions/runs/48919254676): Rust1.100, Ubuntu5/5, macOS3/3, Windows3/3.
- GNU no-FD source35c2cc35; independent Ubuntu CI source1437944a/run[48920331496](https://github.com/nazozero/nazo-state/actions/runs/48920331496) success. It borrows a valid unconsumed pthread_t; only direct ESRCH is native-exit permission. Standard join still consumes the actual owner.
- Witness is not product-wired, not a bounded-resource solution, and not a promise about arbitrary panic-payload Drop. Distinguishing Running/Exited/Unknown/WrongOwner and a lazy cold reclamation entry remain shared work.

## Next actions

1. Gate this exact A+H integration; retain original default evidence and all counterexamples. Push valid integration to #158 without merging.
2. Locate ZeroR4/native singleton existing final evidence; do not duplicate its already completed experiment. Continue default ordinary TCP/embedded root-cause work with H/C on isolated resources.
3. Finish F receiver/Cluster normal-period ownership, Sentinel payload and ordinary cleanup state controls; then test the **actual full combined** runtime against its unchanged parent controls.
4. Run final default O3/ThinLTO/debug1/CGU1 combined whole-chain acceptance against frozen main, including CPU, P99, memory and durability. Independent leaf percentages must not be added.
