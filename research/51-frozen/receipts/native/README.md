# U51 embedded candidate measurements

The fixed candidate is `ce9613752e4dcde5eaca050302e612e53300a7e2`. The previous native engine is `af3f425c13d345e168eddb91dec60ee53baee237`. Both checkouts passed their source manifests before compilation. Rust is 1.100.0, Edition 2024. The two fixed-work executables were rebuilt against their own production source. Official Kevy Embedded 7.0.0 and the generator control execute through the candidate acceptance binary. The crate archive, extracted registry file checks, native production hashes, Rust compiler, locks and actual executable digests are in `identity.json`. The earlier `official-build.log` preserves an unsuccessful attempt to run the full all-platform metadata preflight offline. The supplemental build checked every resolved Linux registry archive and source file against the acceptance Cargo.lock. Three missing foreign-target archives did not participate in those Linux binaries. After all three arrived, the original unmodified acceptance dependency checker validated the complete registry closure. Its results are in `all-platform-dependencies.json`.

## Plans and measurement

- `plan.json` fixes 360 independent processes, order, seeds, work, observers, controls and five paired repeats per cell. `registration.py` generates it once. The core driver was produced by the archived `39ce24bc` generator and verified against its known SHA-256 before compilation. All terms in the original release acceptance crate, including the official Kevy adapter, remain intact. Fixed public-work results are supplemental to the preregistered wall-time suites.
- `extra-plan.json` fixes 180 independent processes before collection. `extra.rs` exercises public bounded runtime borrowed snapshots and their static, distinct-key counterparts and measures two full sweeps, explicit shrink and drop for the earlier sparse-renewal counterexample and controls. `extra_plan.py` generates this plan once. Each snapshot operation returns the observed multiplicity of present positions, including duplicates. The static control receives prepared unique keys and weights and represents a caller that knows the key set. A comparison with arbitrary runtime normalization would be a different contract. The former native API has no generic runtime borrowed snapshot. No equivalent generic Rust-borrowed API is claimed for Kevy.
- Every measured child owns the repository-wide flock for its entire lifetime. Public driver processes share the guest CPU budget 0–4 and individual workers bind to guest CPUs 0–3. Extra single-caller processes use CPU 0. Physical core exclusivity and hidden cgroup ancestors are unknown. Raw observations and unfavorable repeats are retained regardless of review thresholds.
- In the public driver `measurement.process_cpu_wall_window_ns` is the measured wall denominator for fixed work. It includes worker release, completion and the TTL maintenance join. The archived fixed-step driver retains a nominal duration floor in its ordinary `elapsed_seconds` field. Using that nominal field for short fixed work understates capacity. All phase CPU and wall, confirmed work, worker elapsed, setup, warmup, EOF, oracle and explicit cleanup remain in the original records. Child lifetime CPU is divided by the measured operation total only for separately labelled accounting of that complete process. A child lifetime RSS high-water mark can include the launcher's pre-exec pages. Core peak RSS/PSS use the instrumentation inside the Rust child.
- Throughput and full API timing each have a separate process and complete totals. Full timing builds aggregate/read/write histograms for each process. The generator has no native state or final KV oracle. It remains a separate lower-bound measurement. The original transaction workload mutates two counters atomically. The native API represents counters as eight-byte values, and the official Kevy adapter uses integer command semantics. Static and dynamic supplemental API calls use identical generic Rust keys and values. The sweeps have one observation each per process. Quantiles at those counts are unqualified.
- The observed RSS/PSS before and after the extra dynamic/expiry interval are endpoints. The main panel samples peaks. The extra panel reports an endpoint after synchronous store destruction. Allocator retention and other runtime pages can remain resident.
- `native-processes.csv` and `extra-processes.csv` contain per-process values. `native-pairs.csv` and `extra-pairs.csv` retain the five individual ratios and their median, range and review status. A missing role population has no tail ratio. The README in the parent checkpoint applies the comparative service and persistence contracts separately.

## Reproduction

Start from detached, manifest-verified candidate and baseline checkouts immediately under a new scratch directory, with tree names `candidate` and `af3`. Set the ordinary Rust 1.100.0 environment. Use a new output directory to preserve each attempted process identity. The raw versioned plans are inputs. The local paths below match the recorded run except for the paths to the scripts.

```sh
base=/dev/shm/u51-independent-native
bash build.sh "$base/build" "$base/candidate" "$base/af3"
bash build-extra.sh "$base/build"
python3 identity.py "$base"
python3 run.py "$base/build"
python3 extra_run.py "$base/build" 0d75753bbca5915d38b4b67a2b523a5343f681926b84bd0be713d097754a8acd
python3 audit.py "$base/candidate"
```

The two drivers can be started separately on the same machine. Both release the common timing lock after each child. A started attempt has its own marker and one receipt and compressed original stdout. A marker without a final receipt requires separate failure accounting. An existing completed receipt, including a failed exit, is preserved. Keep the raw source identity, plans, controller logs, build logs and environment with the output tables.

During the campaign, U grouped consecutive registered jobs under the timing lock to allow other panels regular turns while reducing long inter-process waits. The initial controller issued each process separately. The continuation controller `block_runner.py BUILD ordinary` or `block_runner.py BUILD extra` executes consecutive blocks of at most 18 or 16 jobs in exactly the original order. A process still has one exclusive attempt marker, one immutable raw record, the same executable, arguments, CPU placement, warmup, measured work and end condition. When the old single-job controller encountered an already-started slot after waiting for the shared lock, its exclusive marker protected that slot. The attempt counts and ID uniqueness are checked from the raw records. Previous launcher logs are retained.

## Reproduce one adverse pair

Choose the case, observer, reference and repetition from the pair CSV. The two matching `raw/<id>.receipt.json` files retain the exact ready-to-run argument vectors, the two environment values used by the fixed-step public harness, the execution mask and the actual binary SHA-256. For an extra snapshot or sweep, use `extra-raw`. To run one arm independently after rebuilding at the paths in the receipt, use a new result filename.

```sh
python3 - RECEIPT_PATH FRESH_STDOUT_FILE <<'PY'
from pathlib import Path
import fcntl, hashlib, json, os, subprocess, sys
record = json.loads(Path(sys.argv[1]).read_text())
binary = Path(record['argv'][3])
expected = record.get('elf_sha256') or record['sha256']
assert hashlib.sha256(binary.read_bytes()).hexdigest() == expected
with open('/tmp/nazo-state-round5-timing.lock', 'a') as lock:
    fcntl.flock(lock, fcntl.LOCK_EX)
    with open(sys.argv[2], 'xb') as out:
        subprocess.run(record['argv'], env=os.environ | record.get('env', {}), stdout=out, check=True)
PY
```

Byte-identical ELF reproduction can depend on build-root paths embedded in debug information. A new ELF needs its own build receipt. A reproduction produces separate evidence and does not replace the registered iteration.
