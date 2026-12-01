# MGET 与并发原生事务

同一进程运行生产 Decoder 和命令分发。一个线程通过公开双键 transaction 不断切换 a、b 到相同的一字节值；另一个线程以生产 MGET 读取 b、a、缺失键 x、b。只接受两种完整的 RESP 字节串，独立构造预期值。Memory、Sync 均用 64 个分片和默认哈希。每 31 次提交保留一段已提交世代的读取时间，以便两个世代都能被观察到。此探针检验一致性，不计入 TCP 性能。

三轮中，Memory 的 4,009,603 份回复和 Sync 的 33,728 份回复都完整匹配，三个 Sync 目录关闭重开后仍为最后一次提交的完整状态。此处的写者使用已存在的**原生固定双键事务**。网络多键写的能力另外评估。

独立 fresh Linux 工作目录复现：

~~~sh
source_dir=$(mktemp -d)
fresh_dir=$(mktemp -d)
git archive 569d3af3accc79f5dab7edb7f7f10b6504cebc5c | tar -x -C "$source_dir"
mkdir -p "$source_dir/crates/nazo-state-server/examples"
cp research/multi-kv/snapshot/probe.rs "$source_dir/crates/nazo-state-server/examples/snapshot_209.rs"
(cd "$source_dir" && cargo +1.100.0 build --locked --release -p nazo-state-server --example snapshot_209)
for n in 1 2 3; do "$source_dir/target/release/examples/snapshot_209" "$fresh_dir/state-$n"; done
~~~

WSL2 Linux、Rust 1.100.0、默认 release 配置，探针 ELF SHA-256 为 cb5191a18954e4880fae4b1ed1bb5d39b10fe6211b934c9ec6921be367b83c05。[实际逐轮计数](rounds.csv)
