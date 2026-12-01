# Reproduce C Memory Pipeline32

Run the paired processes with a dedicated Linux container. The measured instance was Docker Desktop WSL2 with Linux 6.6.114 and Intel i7-14700F, CPU IDs 4–9, cgroup CPU quota max, memory cap 8 GiB. The Rust image digest is sha256:6f14b2b4b278ec0d50aa1d69541c304ce0f95e0f6268487aa9924af1c2e9aebe. Rust 1.100.0 commit 0ef1bc386059596dada8fb65b50425aab2ea637a and release thin LTO are fixed. The physical topology and hidden cgroup/host effects remain unverified.

Prepare the two pinned Git archives with the full Git history available. The first archive uses the frozen full tree because the candidate's workspace and the source manifest refer to it. The second archive contains the historical service, the historical engine inputs it uses, and the inherited remote client supporting files.

~~~sh
git archive --output=candidate.tar ce9613752e4dcde5eaca050302e612e53300a7e2
git archive --output=legacy.tar fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746 \
  Cargo.toml Cargo.lock src README.md rust-toolchain.toml research/75-service research/75-direct-replacement

docker run -d --name nazo-c-next-memory --cpuset-cpus 4-9 --memory 8g \
  rust@sha256:6f14b2b4b278ec0d50aa1d69541c304ce0f95e0f6268487aa9924af1c2e9aebe sleep infinity
docker exec nazo-c-next-memory sh -ec 'apt-get update -qq
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq git python3 build-essential pkg-config util-linux ca-certificates'
docker exec nazo-c-next-memory mkdir -p /work/repo /work/legacy /work/harness /work/out
for name in candidate.tar legacy.tar; do docker cp "$name" "nazo-c-next-memory:/work/$name"; done
for name in patch_harness.py memory_panel.py patch_fixed.py fixed_panel.py summarize_fixed.py \
  patch_open_trace.py open_trace.py summarize_open.py audit.py; do
  docker cp "research/c-next/memory/$name" "nazo-c-next-memory:/work/$name"
done
~~~

In the container:

~~~sh
set -eu
cd /work
tar -xf candidate.tar -C repo
tar -xf candidate.tar -C harness
tar -xf legacy.tar -C legacy
rustc -Vv
CARGO_TARGET_DIR=/work/build-new cargo build --locked -j 3 --release -p nazo-state-server --manifest-path repo/Cargo.toml
CARGO_TARGET_DIR=/work/build-legacy cargo build --locked -j 3 --release --bin nazo-service-research --manifest-path legacy/research/75-service/Cargo.toml
(
  cd harness
  python3 ../patch_harness.py
  python3 ../patch_fixed.py
  CARGO_TARGET_DIR=/work/build-harness cargo build -j 4 --release --locked --manifest-path acceptance/Cargo.toml --bin acceptance-closed
)
export PYTHONPATH=/work/repo/acceptance
taskset -c 4-9 python3 fixed_panel.py
python3 summarize_fixed.py out/fixed-rounds.jsonl out/fixed-results

cp -a legacy open-source
(
  cd open-source
  python3 ../patch_open_trace.py
  CARGO_TARGET_DIR=/work/build-open cargo build -j 4 --locked --release --features bench --bin service-load \
    --manifest-path research/75-service/Cargo.toml
)
taskset -c 4-9 python3 open_trace.py --output out/open
python3 summarize_open.py out/open/open-rounds.jsonl out
python3 audit.py --open
~~~

Do not run build activities on the measurement VM while a timed panel is active. The files in out/raw and out/open/raw are retained in the study container. They include stdout, stderr, raw histograms from the closed tool and actual per-batch timestamps from the trace-enabled open tool. Only hashes and compact tables are checked in. Both runners create new outputs and preserve attempted rows. The plan hashes and executable digests identify the measured process, not an arbitrary rebuilt binary. The included patch_harness.py and memory_panel.py are unchanged Stage83 adapter and verification sources. No production file was changed.



## Recompute the #51 archival 120k/s rows without running workloads

The archive contains raw latency distributions for all 60 Memory processes. Keep it in scratch and export only the selected 15 rows and paired summaries. GitHub Actions artifact access is required.

~~~sh
gh api repos/nazozero/nazo-state/actions/artifacts/15512855712/zip > open-memory.zip
sha256sum open-memory.zip
git show d6b9bbf5584e5bbca06abb3ca29b075fea09e5ae:research/51-frozen/open/verify_arrivals.py > verify_arrivals.py
python3 verify_arrivals.py open-memory.zip verified-all-memory.json
python3 research/c-next/memory/u51_compare.py verified-all-memory.json research/c-next/memory
~~~

The expected zip digest is b1e7e050cbab732b890120d487c89389d760f57d726966820131d616b900fe01. The comparator checks it before assembling the compact results.
