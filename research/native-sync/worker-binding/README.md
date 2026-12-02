# 单库四 WAL 的调用线程归属

按调用线程稳定选择 WAL 的方案保留为可选研究。正式六轮的 4 调用者 4 KiB 覆盖相对官方 Kevy Embedded 7.0.0，吞吐中位 1.072 倍、CPU/op 0.787 倍，六轮各项方向相同。相对原单 WAL，吞吐 1.705 倍、CPU/op 1.103 倍。4 KiB 混合相对 Kevy 中位是 1.090 倍吞吐、0.782 倍 CPU/op。64 B 混合为 0.963、0.998 倍。八调用者和稀疏活跃线程存在明确退化，已确认局部日志尾丢失会留下无前驱的后继，因此保留明确的故障域限制和前次单 WAL 默认决定。[逐项表](TABLES.md) · [初筛预注册](PLAN.md) · [独立复验预注册](CONFIRM.md)

4×4 KiB 的每臂 100,000 样本长进程中，按线程方案的 P99.9 为 11.551 ms，原单 WAL 为 12.239 ms，Kevy 为 10.674 ms。这个分位数来自各一轮，保留实测差距及采样范围。短进程中的写尾部不具逐轮稳定优势。

## 单变量及归因

固定 726dd6b3、Rust 1.100.0、Edition 2024、发布 ThinLTO、默认安全哈希、RTE overlay、256 分片和原锁定依赖。Kevy 为 crates.io 官方 7.0.0，VCS e756b61f68c90f889757914eed4ebe608e1ea0dd，使用 core,persist 及 Always。成功调用及重开相同的公开操作可比较，故障发布合同分列。四 WAL 与 20c188f 的局部调度、完整事务帧、目录边界及全序回放一致。切换只发生在选择已有日志。按调用线程的模式第一次使用 TLS 时付一次进程级原子取号，以后读 TLS。原每次事务 LSN 的原子分配仍在选定 WAL 的准入锁内。没有单独的线程池、日志或同步语义变更。基准没有提供任何 WAL 编号。

S3 的共享 FIFO、S 的有序同步下界、P9 的准入和 20c188f 的首分片路由均未固定稳定调用线程这项同 ELF 消融。LeanStore 已采用每 worker 局部日志和排序恢复。本实现借用了线程归属这一点，保留 Nazo 原有完整事务帧、原生数据锁和独立确认。LeanStore 的持久内存分段、主动日志写者和远端 flush 回避没有进入此实验。[LeanStore 论文 §2.4、§3.1](https://db.in.tum.de/~leis/papers/rethinkingLogging.pdf#page=4) · [S3/S4](https://github.com/nazozero/nazo-state/blob/ede36cb758581b7155b37966fee3409e7a28d3fa/research/parallel-batched/REPORT.zh_CN.md) · [四 WAL 前次实证](../LANES.md)

初筛三轮按线程比按首分片的吞吐中位 1.299 倍，CPU/op 0.899 倍。独立计数中，折合同步由 0.885 到 1.000 次/op，同步在途墙钟由 2.607 到 3.880。四个活跃线程分别获得四条日志，实际上消除了同一 worker 连续随机访问不同首分片所带来的 lane 争用。墙钟在途不等于物理盘并行度，用户态 CPU 未分解到特定锁或缓存指令。按线程的初始化由实测主调用者完成，因此其暖机前分布也是路由规则的一部分。

八调用者初筛同宿主两对，按线程比按首分片吞吐 0.785 倍、CPU/op 1.184 倍。八个已绑定并留存的线程里只有 0、4 活跃时，两个无关键组实际汇入同一日志。显式激活 0、1 时则分开，三对工作量、真实调用、两个 CPU 和同一 ELF 等同。碰撞对照的吞吐 0.609 倍 [0.585,0.665]，CPU/op 1.099 倍 [1.024,1.113]。这给实际线程调度留下明确的适用限制。[稀疏、重开和生命周期原始收据](extra-rounds.jsonl)

## 语义与故障

八个调用线程对同一个键逐笔 ACK，观察到 WAL 序列 0、1、2、3、0、1、2、3。复用线程 0 再次写回同键至 99。按首分片模式打开已验证实际重放顺序、checkpoint 后追加至 100，按线程模式反向重开 100。物理记录中无线程编号，WAL 归属不会影响 reopen。

复用了前一轮真实文件故障打点，适配为按实际线程归属跨两条 WAL。部分帧 SIGKILL 重开 0/0。实际 fdatasync 后注入 EIO，原活库全局 fail-stop，未确认帧可能完整恢复为 1/1。成功 ACK 后立即 SIGKILL 重开 1/1。前驱 A 在 WAL 0 确认，后继 B 读 A 并 Keep，向 WAL 2 写入派生值后确认，SIGKILL 重开 1/2。checkpoint 根同步与第三个 lane 目录同步后停机，重开均为 1/1。无设备掉电声明。[顺序及互开](proof.txt) · [六项故障](worker-fault-receipt.json)

## 已确认局部介质丢失负控

A 成功同步并 ACK，B 读取 A 后写另一个键，成功同步并 ACK。干净关闭后复制数据库。实际物理位置在四 WAL 为 A 走 WAL 0，B 走 WAL 1。所有注入都在副本上进行并同步。原数据真实重开均为 1/2。

| 对 A 的注入 | 单 WAL | 按线程四 WAL |
|---|---|---|
| 在 A 前合法 EOF | 0/0，B 同文件后缀也消失 | 0/2，B 文件摘要保持 |
| 在 A 部分帧内变成 EOF | 0/0，B 同文件后缀也消失 | 0/2，B 文件摘要保持 |
| A 完整帧，CRC 不符 | 拒绝重开 | 拒绝重开 |

这超过正常 SIGKILL 和可信同步后字节仍存在的故障域。单 WAL 也无法辨认整个有效尾部曾存在，顺序组织却使上述尾部损坏同时去除后继。四 WAL 的 0/2 表明它没有在这种局部已确认记录丢失下维持前驱闭包或拒绝打开。任何要求此合同的环境都不适合当前实现。此研究没添加补偿见证。[负控逐案及 ELF](loss-receipt.json)


## 版本与最小补丁

[主面板收据](worker-summary.json) 和 [独立复验收据](confirm-summary.json) 固定测量 ELF、Cargo.lock、源码及逐轮指标。[最小补丁](worker-wal-minimal.patch) 将按线程保留为唯一四 WAL 实验归属，移除研究 ELF 的模式分支。原始 `Store::mutate`、`Store::change_expiration`、`Store::transact` 的提交回调签名复原。原来为首分片路由扩大可见范围的 `Store::shard_for` 和 `WriteItem::hash` 也一并恢复。两个普通 Store 文件与 726dd6b3 相同。普通单 WAL 仍由原构造器默认提供。最小补丁的 workspace release/all-features 通过 139 项，普通 Store 文件及原提交器的源码摘要与基线相同。主测速度归属同 ELF 的研究构建。[最小补丁复验](minimal-receipt.json)

## 复跑

打开独立 Linux 根目录，准备本分支的上一级 `lane-screen.py`、`four-lane.patch`、`probe.c`、`lane-fault.rs`、`lane-fault.py` 和 `lane-fault.c`，并将当前目录脚本置于其下 `worker-route`。使用冻结的 726dd6b3 及 S3 客户端 `ede36cb758581b7155b37966fee3409e7a28d3fa`。复跑以自己的 CPU 拓扑生成新 plan，旧报告里的 RTE affinity 为 182、184、186、188，采样辅助 CPU 183。八调用者另含 185、187、189。

```bash
repo=/absolute/path/to/nazo-state
cd worker-route
mkdir source
git -C "$repo" archive 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63 | tar -x -C source
(cd source && git init -q && git apply ../../four-lane.patch)
tar -cf partitioned-source.tar -C source src/durable.rs src/journal.rs src/lib.rs src/store.rs src/store/batch.rs src/parallel_journal.rs src/partitioned_commit.rs tests/partitioned_checkpoint_edges.rs
git -C "$repo" archive ede36cb758581b7155b37966fee3409e7a28d3fa research/parallel-batched/Cargo.toml research/parallel-batched/Cargo.lock research/parallel-batched/main.rs | tar -x -C source
sed -i 's/open_parallel_with_shards/open_partitioned_with_shards/g' source/research/parallel-batched/main.rs
python3 prepare.py source
rustfmt +1.100.0 --edition 2024 source/src/partitioned_commit.rs source/research/parallel-batched/main.rs
bench=source/research/parallel-batched
cc -O2 -shared -fPIC ../probe.c -o ../probe.so
cargo +1.100.0 build --locked --offline --release --features parallel --manifest-path "$bench/Cargo.toml" --target-dir "$PWD/build"
date -u +%Y-%m-%dT%H:%M:%SZ > prepared-at.txt
python3 run.py
date -u +%Y-%m-%dT%H:%M:%SZ > confirm-at.txt
python3 prepare-confirm.py
python3 confirm-run.py
mkdir -p "$bench/examples" source/examples
cp sparse.rs lifecycle.rs loss.rs "$bench/examples/"
cp order-proof.rs source/examples/
python3 prepare-fault.py ../lane-fault.rs source/examples/worker-fault.rs
rustfmt +1.100.0 --edition 2024 "$bench"/examples/{sparse,lifecycle,loss}.rs source/examples/{order-proof,worker-fault}.rs
cargo +1.100.0 build --locked --offline --release --features parallel --manifest-path "$bench/Cargo.toml" --target-dir "$PWD/build" --example sparse --example lifecycle --example loss
cargo +1.100.0 build --locked --offline --release --features persistence --manifest-path source/Cargo.toml --target-dir "$PWD/build" --example order-proof --example worker-fault
python3 extra.py
python3 loss.py build/release/examples/loss loss-evidence
NAZO_STUDY_WAL_ROUTE=worker build/release/examples/order-proof "$PWD/order-db" write
NAZO_STUDY_WAL_ROUTE=key build/release/examples/order-proof "$PWD/order-db" checkpoint
NAZO_STUDY_WAL_ROUTE=worker build/release/examples/order-proof "$PWD/order-db" read
cc -O2 -Wall -Wextra -Werror -shared -fPIC ../lane-fault.c -o ../lane-fault.so
NAZO_STUDY_WAL_ROUTE=worker python3 ../lane-fault.py "$PWD/build/release/examples/worker-fault" ../lane-fault.so "$PWD/worker-fault-evidence"
```

