# Independent first screen of the inlined Native put path

**Preparation / HOLD. No approved review and no measurement exist for this new
protocol.** It consumes one original ELF payload and cannot compile a product or
driver. Nothing under `tools/research/pr158_native_put_entry` is changed.

## What changed in the qualification

The original stock build [48969211634](https://github.com/nazozero/nazo-state/actions/runs/48969211634)
finished with its machine gate **false** and **zero timing windows**. Its gate
required an independent Memory::put symbol and no growth in selected caller
frames. The symbol was inlined, while selected caller costs did grow. This new
protocol preserves that failed gate, all six failures, its receipt and its
original verifier. It does not set `caller_cost_not_transferred=true`.

Root and independent static review traced the actual candidate server and
Commands ELFs: ordinary None reaches `replace_one` directly; Some reaches the
separate 7611-byte deadline helper. The examined shallow None stack, including
E/DB/store and return addresses, is 320 bytes smaller. However DB saves two more
registers, E's unconditional reservation grows 16 bytes, and the counted SET
entry path grows from 83 to 84 instructions. These facts do not establish speed,
CPU, memory or latency improvement. Long prefixed keys and active Search/deeper
paths are outside that shallow-stack conclusion.

Those facts can support a **separate, explicitly reviewed first ordinary-path
screen**. They cannot turn the old gate green or authorize general adoption. The
new schema, root qualification and result are distinct from the original study.
The explicit verifier never calls or alters the original `verified_payload`.

The compact preregistration records the hashes and necessary metadata from the
already-downloaded small audit, plus the independent qualification evidence at
`/workspace/scratch/c381dc448f24/native-stock-48969211634/qualification.json`
(SHA256 `75fb82931742c8625beb91e0724a83af1f61a3037afc5907da48e036d60cd532`).
The original asm/dossier are referenced, not copied or downloaded again.

## Exact inputs and scope

P is `891f29c29b688577e89af75128fa0ad25aaea83b`, tree
`ef5ff7c1ec864ba78bc338cf73f31d805bc33613`. N is
`b0ed86cabe24c761bcf6df81d4eba8b1385c0b78`, tree
`88e5d31bcbc8956659e7b829a8024bd5a1175a61`. Typed/lifecycle, Counter and other
candidates are not added. Previous independent gains do not imply this
combination's gain.

The only allowed payload is run **48969211634**, artifact **16616246841**,
`native-put-entry-elf-48969211634`. Its original receipt byte hash is
`ea0cc6b7baecd460ec272659b9fa7f22b45bd463b98146291bc14d5dc0fdcdbc`.
The new verifier checks that exact receipt, its original producer's ten-input
ledger, fixed profile/compiler/driver/manifests, independent source/target roots,
first-party `fresh=false`, actual source/out-dir anchors and all seven ELF files.
The shared wire driver remains one file/inode. Artifact extraction may restore
execute permission after byte verification; no ELF bytes are rewritten.

The original producer ledger and new controller ledger stay separate. Every
original package file is also checked against its frozen bytes. The new review
binds the new controller's input digest, including its measure workflow; the attempt records initial and final
identities and cannot complete if either ledger changed. The original receipt
has no `timing_windows` field: zero-history evidence is its original
`audit/binding.json` and `status.json`, whose hashes remain in the preregistration.

The entire original 18-case panel is retained: Native, TCP1, TCP4, Commands and
Request GET/SET/mixed20; Request queue8192; TCP4 mixed50; Request mixed50. All are
Memory, 8-byte keys, 64 keys, 32-byte values and pipeline16. Four AA pairs then
four AB pairs yield at most 288 windows. All original timing/sample bounds,
tail rules, AA thresholds, AB alerts and the 0.8 per-client-pin headroom policy
are unchanged. Every original AA phase completes before eligible AB; an
AA-ineligible case has no AB execution. No window is retried or replaced.

This is fixed-short-key ordinary coverage with no active Search index. It does
not cover general key shapes, deep indexed/observed paths, persistence modes,
first-use Lua or global PR acceptance. All existing GET, TCP4 SET/mixed50,
Commands mixed20 and Request SET/queue8192/mixed50 counterexamples remain relevant.

## Separate root review and execution

`review-template.json` is **HOLD**. It records no approved inline route,
correctness result, risk acknowledgment or execution permission. Root must
review the actual server and Commands routes and caller risks, bind each source's
correctness evidence, acknowledge every old gate failure and known boundary,
and approve only the first screen using the new schema.

P's existing correctness evidence is a fresh O0 all-features seven-control local
gate on an identical tree, not a public default-release CI result. Its receipt is
`/tmp/nazo-state-a-correctness-20261212/lifecycle-o0-build-native-put-common-all-r1.json`,
SHA256 `332c7347a07d293d81bc04142770db1a757f7241ad06d522b8af339392223ae3`.
The executed local SHA `a038a2a0ddbbebbbd4f9fc8565eb86f6227cd9e2` has P's tree.
N's already-reviewed default/without-Search seven-control evidence is in
[48964682386](https://github.com/nazozero/nazo-state/actions/runs/48964682386).
These remain correctness evidence only; the template does not approve them for
root.

After helper review, root can obtain the new controller digest without a payload:

```sh
python3 -B tools/research/pr158_native_put_entry_inlined/study.py describe
```

The approved review belongs at
`research/pr158-session-a/native-put-entry-inlined-study-20261212/REVIEW.json`,
outside the frozen controller inputs. The measure-only workflow is triggered
only by that path on this independent branch. It requires the HEAD commit to
introduce the review as a new file and workflow attempt1; modifications or reruns
cannot replace the first attempt. An initial helper-only publication does not
start this measurement workflow. Existing repository CI is unchanged and may
still run its ordinary Cargo checks on a push.

The workflow validates the new review before its single direct CI artifact
download by the fixed artifact ID/run. It installs no Rust toolchain, fetches no
product sources and has no build fallback. Measurement reuses the old contracts,
framework, measurement, topology, launch validation and CPU headroom calculations.
The same old failure-storage adapter is used in memory; original source files and
the old verifier remain untouched.

The outer process holds the shared resource lock. The child checks actual parent
PID/start time, session/PGID, owned stdout/stderr, in-progress launch receipt,
fixed budget, OS environment and output/work/storage directory incarnations,
then independently confirms the resource lock remains held. Actual affinity,
physical groups, visible ancestor quotas and client-pin sharing are retained.
No host exclusivity or old-environment equivalence is claimed.

The new `owner_signals.py` is a narrow cancellation adapter. SIGINT/SIGTERM only
record a pending cancellation; explicit waits deliver it after the caller owns
the child handle. Cleanup absorbs repeated signals and preserves the original
INT30 / TERM30 / KILL5 sequence. `waitid(WNOWAIT)` retains the leader's identity
through the final group signal. A scoped Linux subreaper collects only adopted
children of that owned PGID, then restores its previous setting. A surviving
descendant is cleaned up and causes HOLD, never a successful build/measurement.
The original `owned.py` and `framework.py` bytes remain unchanged. The stock
command adapter is provided for the separate typed helper; this new Native
controller exposes no build entry.

Failures preserve all attempted/partial windows and the original storage. Raw
failed-writer evidence is read/copied only after the owned process group is
quiescent. A later attempt requires a separately authorized protocol; this study
contains no retry/replacement path. A successful job means execution completed,
and its best possible status is `COMPLETE_DESCRIPTIVE_ONLY` with
`performance_accepted=false` and `old_machine_gate_passed=false`.

## Lightweight controls

Controller tests use synthetic nonexecuted ELF files and short owned Python
probes. No real payload, product, compiler or performance window is consumed:

```sh
python3 -B -m unittest discover -s tools/research/pr158_native_put_entry_inlined -p test_study.py -v
python3 -B -m unittest discover -s tools/research/pr158_native_put_entry_inlined -p test_owner_signals.py -v
```
