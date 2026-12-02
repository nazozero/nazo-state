# Reproduce without repeating historical studies

Rust 1.100.0, Edition 2024. Use a Linux filesystem that implements file and
directory synchronization and atomic replacement. This run used three CNB KVM
containers, EPYC 9K65, 8-vCPU cgroup quota, default affinity, overlay filesystem
under `/root`. Physical cores and storage were not exclusive. No PMU claims.

Check out the candidate and keep its root and acceptance Cargo locks unchanged:

```sh
cargo +1.100.0 fmt --all -- --check
cargo +1.100.0 clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo +1.100.0 test -p nazo-state --no-default-features --locked
cargo +1.100.0 test -p nazo-state --features persistence --locked
cargo +1.100.0 test --workspace --all-features --locked
cargo +1.100.0 test --workspace --all-features --release --locked
cargo +1.100.0 build --release --workspace --locked
test_bin=$(cargo +1.100.0 test --locked --features persistence --test write_contract --no-run --message-format=json | python3 -c 'import json,sys; print(next(o["executable"] for line in sys.stdin if (o := json.loads(line)).get("executable") and o["target"]["name"] == "write_contract"))')
python3 tools/acceptance/check_write_contract.py --test-binary "$test_bin" --data-root /tmp --output /tmp/write-faults.json
python3 crates/nazo-state-server/tests/linux/write_contract.py target/release/nazo-state-server --output /tmp/write-service.json
```

The workflow also runs existing directory-sync, owned-batch, Linux admission,
acceptance-tool and Python gates. These remain required; the focused new tests
do not replace them.

To rebuild the measured public-API adapters, prepare these three independent
source directories, using Git worktrees or the exact archived source snapshots:

| Directory | Source |
|---|---|
| `/root/nazo-main5498` | `5498d2ee9c779de99644a19342225681ce82d7e4` |
| `/root/nazo-write-contract` | candidate implementation `ce422b49ea39d3f22c20fde72a5d0488d942d4a6` |
| `/root/nazo-a2069` | `05972e0732ecd1a3b36aff8f5637c753fd45bc6e` |

Copy the candidate `examples/reliability_probe.rs` unchanged into `examples/`
of both historical trees. The harness is not a production-source modification.
Build each from its own directory with its own Cargo.lock:

```sh
# main
cargo +1.100.0 build --example reliability_probe --release --features persistence --locked
# candidate: compile its Write public-API adapter
cargo +1.100.0 rustc --example reliability_probe --release --features persistence --locked -- --cfg write_candidate
# #69: compile its existing AsyncStore + wait_written adapter
cargo +1.100.0 rustc --example reliability_probe --release --features persistence --locked -- --cfg a2
```

All use release, thin LTO, one codegen unit, default target CPU and safe hashes.
The core dependencies share their pinned versions; #69 has its historical lock
without the later workspace/server dependency. No dependency updates were made.

Run only the needed panels, alone on a host. In the recorded run, p57 ran
`baseline` and the later memory control; 4dv ran `write`, `maintenance`, `counts`
sequentially. 2oa ran correctness. Cross-host absolute comparisons are invalid.

```sh
python3 research/write-contract/run_panel.py --group baseline --output /root/write-results/baseline.jsonl
python3 research/write-contract/run_panel.py --group write --output /root/write-results/write.jsonl
python3 research/write-contract/run_panel.py --group maintenance --output /root/write-results/maintenance.jsonl
python3 research/write-contract/run_panel.py --group counts --output /root/write-results/counts.jsonl
```

The extra 18-process Memory control was registered after the original short
panel showed a regression. It uses six permutations and 1,048,576 operations:

```sh
# In the candidate directory; retain the all-mode measured ELF above.
CARGO_TARGET_DIR=/root/wc-sync-adapter cargo +1.100.0 build --example reliability_probe --release --features persistence --locked
python3 research/write-contract/memory_isolation.py
python3 research/write-contract/elf_memory.py
```

Recalculate tables without benchmarking:

```sh
python3 research/write-contract/analyze.py
```

The [draft artifact archive](https://github.com/nazozero/nazo-state/releases/tag/untagged-afdf0e6539a298e9efa4)
contains actual measured source and four ELF files, outside Git history.
Archive SHA-256: `bf48e30c43d89aea28f6ad50bdc821da80b7572c9f6fe055e1ffc953f089c6f6`.
`results/measured-source.json` and each panel identity record pin compiler,
inputs, Cargo locks, environment and actual ELF. The final source adds a test-only
Write instantiation and normalizes harness newlines. Rebuilding its native probe
changed the full ELF digest from `70be7f66…` to `25b21eea…`; `.text` remains
`980159f728184463b053e309d74b012a2d5308db088d3004d34f99d6445e5415`
and `.rodata` remains
`962b5e4ee3099eb2baf41e8c3166c8046177dd1c5aeace08a6f92b1fb09a398e`.
Do not label the two full ELFs identical. Final service dispatch places the new
commands after existing commands; full CI validates that final source.

The section comparison receipt is `results/elf-source-equivalence.json`.
Inspect extracted copies, and pass an explicit output ELF to `objcopy` so that
section inspection does not rewrite the measured input ELF:

```sh
sha256sum measured/reliability_probe rebuilt/reliability_probe
objcopy --dump-section .text=/tmp/measured.text --dump-section .rodata=/tmp/measured.rodata measured/reliability_probe /tmp/inspection-copy
objcopy --dump-section .text=/tmp/rebuilt.text --dump-section .rodata=/tmp/rebuilt.rodata rebuilt/reliability_probe /tmp/inspection-copy
sha256sum /tmp/measured.text /tmp/rebuilt.text /tmp/measured.rodata /tmp/rebuilt.rodata
```
