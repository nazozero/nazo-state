# PR #158 · Session A checkpoint

Updated 2026-12-12 UTC. Main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; PR before this integration `bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68`. Remains draft, unmerged. Default release acceptance is **NOT complete**.

## Adopted and current integration

- G TimeSeries routing fence `a0979111a021489014550549fb1177ed83d55637` is in PR.
- F FULLRESYNC admission `aca6bdb53ac2167894e7fb37ccae42582c77e28b` → `87d8f43210c72ba2df48f388221360455f16ebe1` is in PR320. Original all/O0 and replication/O3 parent/candidate controls remain evidence. PR CI [48916221174](https://github.com/nazozero/nazo-state/actions/runs/48916221174): 19/19 success; comparison48916221217 success. Ordinary CI CGU128 is not default CGU1 performance acceptance.
- This candidate integrates the **measured combination** A tracking `5b9f46e14e538c6ce63a7c202962dde2a0a1a2c1` + H short-command report reuse `8e3162018c4b263cd759663ec7ed82811cc1d5f8` + H diagnostic cold split `79a98d44c00dd423989b4c3387250e570eefda28`, and A common controls `be399348fc25a5041a51b5aee1afe8209c765aca`. The product source matches H joined; test-only additions do not imply a new measured performance gain.
- H [frozen report and receipt](https://github.com/nazozero/nazo-state/tree/e0e4fabf5d71f6211129dcd18eabcd41d2b195e2/research/pr158-session-h): joined default ELF SHA256 `a59fe7baa99130d0fdd93d233601d2a51b1b3cdf0772155928ba8932386a170f`; GET/SET/MGET4/80:20 throughput vs PR +6.95/−0.12/+4.39/+4.77%, CPU −6.68/−0.94/−3.41/−6.06%, batch P99 −5.54/−1.71/−3.46/−4.81%. SET has no stable gain. Full ordinary TCP still 44–56% below main. H-only is not the combined gain. Storage338969e and slim are not integrated; their adverse controls remain in the report. This combination on parent320 is public `94c4e7fc814990521426256e4fc98afd19491948`: ordinary CI48922432970 16 success/2 expected skipped; local d78 TCP dynamic SLOWLOG/config/EXEC/Lua-error statistics controls 2/2 all/O0, ELF `2c28b2f71f30f9817c40fb17b10697f6455ac50fb11206fd775a9d4f07be60ba`. Those are not gates for the new bbf composition. Current-head combination gates remain pending.

- Latest PR bbf UNPAUSE resume admission is retained, including its unchanged turn controls. Push48920364670 and PR48920369016 succeeded; Redis comparison48920368978 failed only at client-pause step29, precise difference unavailable. The script statically requires the pinned Redis8.12 ALL-pause timing, but no original Traceback has been obtained; do not invent an actual mismatch or erase the assertion.
- H current-head report `18ac31ce42226e04e32a0f32d15d85aecbcce5af`: bbf vs main at16 connections/P16/64B GET/SET/MGET4/mixed throughput −48.76/−53.95/−45.61/−52.27%; CPU/P99/PSS adverse in all four cells, 6/6 pairs. No attribution to bbf alone. C command-identity52a61497 and H protected-read clock/observation/admission candidates are independent and unvalidated for adoption.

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
- Current combined owner local `944b8a3a7d39cb43c8fc0d31c89e978d84fb9fd6`, tree `a6a59495d0ad290bbdb5d47267823e282faf7fd0`, `/workspace/scratch/4d4e8a4886fb/lifecycle-integration`. Contains bounded Queue, Lua terminal registration, Shutdown, Persistence, Failover and outer runtime ownership. Also retains bbf Resume plus permanent A terminal latch, and Sentinel d0e03838 with unchanged3990 script oracle. Static only for this composition; payloads stay through actual joins and terminal state publication before lock-free destruction.
- Actual **distinct** O0 gates: all822c4c1f39/39; Failover11713/13; combined minimale25016/16; combined Lua-onlyc9b11/11. These are not one head's combined test count. Latest full-feature runtime has NOT compiled/validated.
- Local original receipts: `/workspace/scratch/4d4e8a4886fb/lifecycle-o0-build-failover117-all-r1.json`, `lifecycle-o0-build-lifecycle-e250-minimal-r1.json`, `lifecycle-o0-build-lifecycle-c9b-lua-r1.json`. ENOSPC and Lua-only initial cfg failure are retained. Exact source/ELF binding is in each receipt; no re-archive.
- Required order: Lua fence/client close → gate-only drain → Failover stop and nonterminal Follower revoke → leave all producer/Source scopes → actual Failover join → Reaper stop/join after all other producers are quiescent → permanent Follower stop/join; keep module strong owners through the actual Reaper join. F's blocked network-failure experiment was not executed; F ordinary in-process cleanup8874856a passed4exact/16group with no socket path; full outer composition remains pending.
- F receiverc03e8ed2 and Cluster370df30c actual ownership controls are correctness-only; normal-period retired-resource boundedness remains HOLD. Sentinel d0e03838 independently passed24outer/8child; composition still pending. Do not substitute terminal-only cleanup for normal-period reclamation.

## Shared native exit witness

- Public proc/Mac/Windows source00684902; independent libc-only CI [48919254676](https://github.com/nazozero/nazo-state/actions/runs/48919254676): Rust1.100, Ubuntu5/5, macOS3/3, Windows3/3.
- GNU no-FD source35c2cc35; independent Ubuntu CI source1437944a/run[48920331496](https://github.com/nazozero/nazo-state/actions/runs/48920331496) success. It borrows a valid unconsumed pthread_t; only direct ESRCH is native-exit permission. Standard join still consumes the actual owner.
- Explicit `ExitProbe::{Running,Exited,Unknown,WrongOwner}` public9a50f1ee is verified by independent Rust1.100 CI48923064486: GNU5/5, actual musl/proc6/6, macOS5/5, Windows5/5. Witness alone is not a bounded-resource solution or product-wired.
- Cold Reaper localab9e76c9/tree56f25194: fixed2 Weak slots, one lazy worker, register/activate only at first actual dynamic need. NativeExited permits the standard join; Pending schedules cold retry. Same-source std-only O0 12/12, zero timeout; receipt `/workspace/scratch/4d4e8a4886fb/cold-reaper-ab9-r1/receipt.json`. Independent review confirmed the cold panic carrier retains last owner and original payload until real join/sticky publication. Full module composition and cross-platform Reaper CI remain pending; no claim about infinite or recursive-double-panic destructors.

## Next actions

1. Gate this exact A+H integration; retain original default evidence and all counterexamples. Push valid integration to #158 without merging.
2. Locate ZeroR4/native singleton existing final evidence; do not duplicate its already completed experiment. Continue default ordinary TCP/embedded root-cause work with H/C on isolated resources.
3. Finish F receiver/Cluster normal-period ownership, Sentinel payload and ordinary cleanup state controls; then test the **actual full combined** runtime against its unchanged parent controls.
4. Run final default O3/ThinLTO/debug1/CGU1 combined whole-chain acceptance against frozen main, including CPU, P99, memory and durability. Independent leaf percentages must not be added.
