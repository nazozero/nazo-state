# Reproduce 20901 MGET and ordinary-path screen

The frozen MGET candidate is 569d3af3accc79f5dab7edb7f7f10b6504cebc5c. Its parent and ordinary control is 87f0b5067c5d2fd50e8346ae33754f692fdf8cb9. The ordinary panel uses the exact prior 20801 client ELF. The MGET panel uses a separate common client made from the same source and the local patch_mget.py. Redis and Valkey are rebuilt using the frozen official reference builder and its default jemalloc profile.

Prepare exact input archives from a Git checkout that contains all three committed trees. The prior acceptance client source is ce9613752e4dcde5eaca050302e612e53300a7e2.

~~~sh
git archive --output=baseline.tar 87f0b5067c5d2fd50e8346ae33754f692fdf8cb9 \
  Cargo.toml Cargo.lock rust-toolchain.toml README.md src crates
git archive --output=candidate.tar 569d3af3accc79f5dab7edb7f7f10b6504cebc5c
git archive --output=harness.tar ce9613752e4dcde5eaca050302e612e53300a7e2

docker run -d --name nazo-multi-kv-perf --cpuset-cpus 4-9 --memory 8g \
  rust@sha256:6f14b2b4b278ec0d50aa1d69541c304ce0f95e0f6268487aa9924af1c2e9aebe sleep infinity
docker exec nazo-multi-kv-perf sh -ec 'apt-get update -qq
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq git python3 build-essential util-linux ca-certificates'
docker exec nazo-multi-kv-perf mkdir -p /work/repo /work/harness /work/multi81/baseline \
  /work/multi81/candidate /work/multi81/harness /work/multi81/out
~~~

Copy baseline.tar and candidate.tar to /work/multi81, harness.tar to /work, patch_harness.py, patch_fixed.py and memory_panel.py to /work, and patch_mget.py, run.py and summarize.py to /work/multi81. Run the following in the container:

~~~sh
set -eu
cd /work
tar -xf harness.tar -C repo
tar -xf harness.tar -C harness
(
  cd harness
  python3 ../patch_harness.py
  python3 ../patch_fixed.py
  CARGO_TARGET_DIR=/work/build-harness cargo build -j 3 --locked --release \
    --bin acceptance-closed --manifest-path acceptance/Cargo.toml
)
(cd repo && taskset -c 4-9 python3 acceptance/build_references.py --output /work/multi81/refs)
cp -a /work/harness/. /work/multi81/harness/
cd /work/multi81
for arm in baseline candidate; do
  tar -xf "$arm.tar" -C "$arm"
  CARGO_TARGET_DIR="/work/multi81/build-$arm" cargo build --locked -j 3 --release \
    --manifest-path "$arm/Cargo.toml" -p nazo-state-server
done
(
  cd harness
  python3 ../patch_mget.py
  CARGO_TARGET_DIR=/work/multi81/build-client cargo build --locked -j 3 --release \
    --bin acceptance-closed --manifest-path acceptance/Cargo.toml
)
export PYTHONPATH=/work/repo/acceptance
taskset -c 4-9 python3 run.py --candidate-sha 569d3af3accc79f5dab7edb7f7f10b6504cebc5c
python3 summarize.py --complete
~~~

Finish all builds before timing. Use new result and reference directories, and do not restart a failed ID into the same directory. The scripts verify the Git archive commit markers and ELF hashes, write the finite plan before measurement, and retain setup, warmup, fixed measured counts and final full-payload oracle. Original stdout, stderr, HDR buckets and the full upstream tracked file maps stay in the test container. The compact report preserves each run's hash, verified metrics and actual effective Memory reference settings.

For MGET, the first slot is present. Remaining slots choose among distinct present keys, the first key repeated, and absent binary keys by a fixed eight-case rule. Every process exercises all eight patterns during setup. Each result verifies the exact array length and matches each slot against that slot's full expected binary value or nil. Verification applies to the measured and warmup calls. The pilot exercised both MGET shapes against the frozen candidate before the performance plan.

