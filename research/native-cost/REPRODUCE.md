# Reproduction

Base 1be418ac11b1df90e8291968b74f0a56ea16e70f, Linux x86_64, Rust 1.100.0 (0ef1bc386059596dada8fb65b50425aab2ea637a), LLVM 23.1.5, Edition 2024. Fresh git archive on original C EPYC KVM container, cgroup v1 CPU quota 800000/100000, four CPU allowlist 48,49,50,379. Shared host. No hardware-counter attribution. Core, hasher, allocator, dependency lock and release profile from production. No persistence feature. Cargo.lock SHA-256 9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02.

The research files are outside src. In a fresh Linux checkout with these research files available, extract base into a new empty build directory. For an exact reproduction the original absolute build directory was /root/native-cost-01; paths can affect ELF identity.

~~~sh
base=1be418ac11b1df90e8291968b74f0a56ea16e70f
scripts=$PWD/research/native-cost
builddir=$(mktemp -d)
git archive "$base" | tar xf - -C "$builddir"
cd "$builddir"
cp "$scripts/probe.rs" examples/native_cost.rs
cp "$scripts/guard.rs" examples/guard.rs
python3 "$scripts/pinned.py" examples/pinned.rs
cargo +1.100.0 build --release --locked --example native_cost --example guard --example pinned
sha256sum target/release/examples/{native_cost,guard,pinned}
for r in 0 1 2 3 4 5; do taskset -c 48,49,50,379 target/release/examples/native_cost "$r" >> results.csv; done
for r in 0 1 2 3 4 5; do target/release/examples/guard "$r" >> guard.csv; done
for r in 0 1 2 3 4 5; do target/release/examples/pinned "$r" >> pinned.csv; done
~~~

The last two fixtures pin each worker to the C CPU IDs. Adapt the IDs on a different host and identify the new build separately. All positive/negative results, including unpinned counters and throughput outliers, are retained. The independent counts are not the dynamic instruction counts of the timed executable path. Intervals include timestamp overhead. Scope of the pointer table, extra guard and writer exclusion is documented in the report. Each initial probe checks all 131072 returned Record markers and final resident length. The observation of drop is immediate in both sampled and unsampled operations.

|ELF|Measured SHA-256|
|---|---|
|native_cost|81d691ec8c5124c776ef135c11419a1452a4b436e33ace1f7bb84ae5dcb2b61e|
|guard|12e60aadbede2afac2700463e5c19a94d09078a425dc0c89d08d7f3bf62a5a69|
|pinned|7abfe87f1030b5e41c374a9b23aa5993b5630bebd7db7074b3bf4dc0cc4096e8|

Read saved results without rebuilding: python3 research/native-cost/analyze.py. Each primary CSV is in execution order. Results: count,offset,hash,equal,unequal; layout,row_bytes,shard_bytes,optional_instant_bytes; model,round,filter,ops,elapsed_ns; take,round,samples,remove_ns,marker_ns,drop_ns,oracle_ns. guard.csv: round,extra_guard,ops,elapsed_ns. All elapsed stage columns in take rows are sums across sampled calls. CPU/op and application tails are quoted only from the earlier, independently identified data.
