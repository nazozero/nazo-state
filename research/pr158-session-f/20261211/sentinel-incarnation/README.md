# F: bind Sentinel work to one monitor lifetime

Base: `4b416d3c74691510a3a2bec69d119de93d9d2979`. Research head: `7a5a45deda8132178b4800aca7f4b9eb354d2d17`.

A monitor name and address can be removed and recreated before a worker takes its next snapshot. Cached authenticated connections, timers, INFO observations, quorum replies and internal HELLO subscriptions must belong to the removed lifetime, even when the replacement uses identical credentials. A name/address/auth comparison cannot distinguish those lifetimes.

The production change assigns checked process-local u64 incarnations under State's existing mutex. Recovery allocates fresh identities before starting the monitor; failed saves do not rewind allocation. Per-name groups replace their peers and timers on identity changes. Probe results, quorum entry/application, internal HELLO source and destination, publication, and failover entry/application verify their original owner. The wire and persisted JSON formats are unchanged. Stable groups and unrelated monitor names retain their connections. The neutral observation/application split makes the same normal-I/O oracle usable on both source trees.

## Actual evidence

[Run 48776336813](https://github.com/nazozero/nazo-state/actions/runs/48776336813), job 149953054911, completed successfully. Parent and candidate compiled serially in the same checkout and target using Rust 1.100.0, O0, debug assertions, debug information disabled, normal default service features. The two new tests are byte-identical between arms.

| Scope | Parent | Candidate |
|---|---:|---:|
| New exact lifetime oracles | 2 precise failures, exit 101 | 2 passes |
| Existing promotion/timeout/transition/name-isolation controls | 8 passes | 8 passes |
| Full candidate library | not rerun | 166 passed, 0 failed, 0 ignored |

All six stale-observation checks are false on the parent and true on the candidate. In the same-auth replacement case the parent reuses all four old connections. The candidate closes alpha connections 1/2, retains beta 3/4, creates alpha 5/6 and receives fresh INFO. The assertions also check stable reuse and cleanup.

The complete original ZIP is retained here, SHA-256 `11d711364e20c506662b5798ababc0117cc198d7f65040573fbbd498c1348953`. Independent review checks all 51 archive members, both sets of 520 source inputs reconstructed from Git plus the recorded patches, all 20 exact results and log hashes, actual Cargo artifact profiles and the 166-test final summary. `independent-review.json` records 2272 checks and zero failures. The production checkout was additionally compared against all 520 candidate input hashes before publication.

The original artifact excludes libtest ELF bytes. The two ELF hashes are cross-checked runner build/execution records; this is not a local rehash of binaries. This is correctness evidence, not throughput or tail-latency evidence. Complete advance-phase/recovery-branch coverage and SET/RESET configuration revision semantics remain outside these two new oracles. REMOVE does not synchronously cancel network I/O already issued by the old lifetime.

## Recheck

Use a repository containing both base and research commits; fetch the research branch if necessary. The verifier writes only its requested output and a temporary reconstruction directory.

```sh
python3 -B verify.py --repo /path/to/nazo-state --zip original-run-48776336813.zip --output /tmp/sentinel-incarnation-review.json
```

The preparation manifest is retained unchanged and deliberately says static preparation only. The actual execution and independent review above supersede that earlier stage; it must not be silently rewritten into a runtime receipt. Full default/Clippy/ThinLTO CI for the resulting production commit remains a separate gate.
