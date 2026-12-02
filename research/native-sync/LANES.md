# 单库四 WAL 验证

**保留单 WAL 默认路径。** 四 lane 在部分四调用者场景提高吞吐，CPU/op 始终存在显著代价，单调用者的 4 KiB 吞吐三轮均下降。候选保存在 [源码补丁](four-lane.patch)，没有生产晋级。

## 吞吐及成本

726dd6b3 和候选共用一个 ELF，借用 S3 的公开 API 客户端。每调用者固定 512 或 1024 个请求，候选及串行各三轮。每轮重新填充 512 个键，256 分片，保留默认安全哈希。普通写使用每调用者自有键，混合为 50% 读、25% 单键更新、25% 双键原子更新。混合的双键不同，性能面板没有强制落到不同 lane。固定工作量的最后一段可能有早结束的调用者，逐轮保留该段比例。

| 负载 | 吞吐比 | CPU/op 比 | RSS 比 | PSS 比 | 写 P95 比 | 写 P99 比 |
|---|---:|---:|---:|---:|---:|---:|
| 四调用者 4 KiB 覆盖 | 1.218 | 1.250 | 1.004 | 1.001 | 0.908 | 0.787 |
| 单调用者 64 B 覆盖 | 0.982 | 1.073 | 1.010 | 1.005 | 1.152 | 1.170 |
| 单调用者 4 KiB 覆盖 | 0.943 | 1.012 | 0.997 | 1.000 | 1.059 | 0.959 |
| 四调用者 64 B 混合 | 1.182 | 1.247 | 0.992 | 0.998 | 0.971 | 0.901 |
| 四调用者 4 KiB 混合 | 1.200 | 1.239 | 0.995 | 0.999 | 0.985 | 1.063 |

比值为候选除以串行。四调用者 4 KiB 覆盖吞吐三轮为 1.218、0.956、1.283，CPU/op 为 1.250、1.273、1.223。混合负载 API 的读、写、事务延迟分别保存。P99.9 未达到每过程每角色的 100,000 样本门。60 个正式进程均通过完整值和正常重开验证。正式数据不包含系统调用探针开销。[逐轮](lane-rounds.jsonl) · [绝对值、配对和 ELF](lane-summary.json)

独立探针中各次同步的 CPU 用执行该调用的线程 CPU 时钟计算，包含时钟边界开销。四调用者 4 KiB 覆盖的同步次数由 0.493 上升到 0.898 次/op，在途的墙钟时间积分由 0.987 上升到 2.615，单次同步墙钟约 1.284→1.487 ms。两者都写 2 次/op，malloc 2.527→2.924/op，realloc 约 10.16→10.13/op。每次同步的线程 CPU 均约 29 µs。四 lane 因合批减少而重复做同步。其额外 CPU 集中在这些系统调用内，探针未量化底层文件系统内部各项工作的份额。[计数](lane-diag-receipt.json) · [独立 CPU 边界](lane-cpu-receipt.json)

| 配对 | 总 CPU 增量 µs/op | sync 窗口 | write 窗口 | 其余 CPU |
|---|---:|---:|---:|---:|
| 1 | +8.68 | +11.60 | +1.23 | −4.15 |
| 2 | +7.32 | +11.37 | +0.97 | −5.02 |
| 3 | +7.85 | +12.23 | +0.87 | −5.24 |

## 合同及验证

每个已锁数据分片归属一条 WAL。事务以首声明分片选择 WAL，完整变更始终是一个校验帧。序号在该 lane 的本地准入锁里发放，维持本 lane 的记录递增。由数据锁保证的依赖发生在发布之后，恢复按全局序号合并各自有序的有效帧。错误位全库共享，首次观察到失败就唤醒所有 lane 的等待者。已持久并在未知故障前成功返回的独立事务保持成功；已发现失败的库要求重开。旧的单文件路径以原构造器打开，研究格式显式使用 `open_partitioned_with_shards`。非空旧库和有效研究库的错误构造器拒绝打开，未提供迁移。

checkpoint 在所有数据分片独占期间先同步带截止序号的权威快照，再顺次清理各 lane。缺道、丢根、回退的根和已清理边界的冲突拒绝恢复。每条 WAL 保持已有的完整坏 CRC 和未完成尾记录区分。S3 的有界多路回放变体保留每 lane 一个帧缓冲，先验证和处理各 lane，再执行合并解码。

139 项 release/all-features workspace 验证通过。六个独立 Linux 故障案例均验证了实际 WAL 归属不同键组。两键中途部分写并 SIGKILL 后恢复 0/0。真实 fdatasync 成功后注入 EIO 时，活库 fail-stop，重开为 1/1。收到 ACK 后重开为 1/1。依赖案例 A 先在 WAL 3 确认，B 在同一事务读该值并 Keep，向 WAL 2 写入派生值并确认后杀死进程，重开为 1/2。根目录同步后杀死进程，四 lane 仍在旧 cutoff；第三条 lane 的目录同步后杀死进程，前三条 cutoff 已前进，末条仍旧。两组均恢复 1/1。进程终止保留内核和虚拟后端，不代表设备掉电验证。[故障逐案](lane-fault-receipt.json) · [cutoff 验证](lane-correctness.json)

S3 已证明完整事务日志加序号能实现独立同步及正确合并。其共享准入让四调用者 4 KiB 的 sync/op 从约 0.41 升至 0.62，吞吐中位数 0.999 倍，CPU/op 1.083 倍。S4 用最小批量门降低了同步数，在两个调用者时引入独立操作的准入等待，仍未全过吞吐与 CPU 门。当前四 lane 删除全局队列争用，合批依旧受有限就绪请求约束。#67 A2 把同步移到屏障后，在其独立提前可见或 Write 确认合同中减少等待，不能用于这里的强同步排名。[S3/S4](https://github.com/nazozero/nazo-state/blob/ede36cb758581b7155b37966fee3409e7a28d3fa/research/parallel-batched/REPORT.zh_CN.md) · [A2](https://github.com/nazozero/nazo-state/blob/05972e0/research/optional-durability/REPORT.zh_CN.md)

跨 WAL 并发可以保留已观察故障后的全局拒绝。一项更严格的要求若还禁止 B 在先票 A 未来报错时已独立返回，则 B 必须先知道 A 的结果。C 的实验没有采用这种额外的全局成功前缀。普通强同步中确认的完整记录、依赖顺序和业务值的持久证据仍在。自然合批和独立同步都需要就绪请求，固定四调用者无法仅靠增加 lane 维持原批大小。

## 最小复跑

把以下研究脚本置于 `/workspace/nazo-current-native-sync`。以 Rust 1.100.0 和对应锁文件构建。实际主面板、诊断、故障使用不同 ELF，身份分别固定。源码补丁和锁文件可无需原始数据库重建。

```bash
repo=/absolute/path/to/nazo-state
mkdir partitioned
git -C "$repo" archive 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63 | tar -x -C partitioned
(cd partitioned && git init -q && git apply ../four-lane.patch)
tar -cf partitioned-source.tar -C partitioned src/durable.rs src/journal.rs src/lib.rs src/store.rs src/store/batch.rs src/parallel_journal.rs src/partitioned_commit.rs tests/partitioned_checkpoint_edges.rs
git -C "$repo" archive ede36cb758581b7155b37966fee3409e7a28d3fa research/parallel-batched/Cargo.toml research/parallel-batched/Cargo.lock research/parallel-batched/main.rs | tar -x -C partitioned
sed -i 's/open_parallel_with_shards/open_partitioned_with_shards/g' partitioned/research/parallel-batched/main.rs
cargo +1.100.0 test --locked --offline --release --workspace --all-features --manifest-path partitioned/Cargo.toml
cargo +1.100.0 build --locked --offline --release --features parallel --manifest-path partitioned/research/parallel-batched/Cargo.toml --target-dir "$PWD/partitioned-bench"
python3 lane-screen.py
cc -O2 -shared -fPIC -o probe.so probe.c
python3 lane-diag.py
python3 lane-cpu.py
mkdir -p partitioned/examples
cp lane-fault.rs partitioned/examples/
cargo +1.100.0 build --locked --offline --release --features persistence --manifest-path partitioned/Cargo.toml --example lane-fault
cc -O2 -Wall -Wextra -Werror -shared -fPIC -o lane-fault.so lane-fault.c
python3 lane-fault.py partitioned/target/release/examples/lane-fault lane-fault.so lane-fault-evidence
```

`git archive` 需要包含这两个提交的本地 Git 仓库。迁移机器时记录 CPU 编号、文件系统、工具链和新 ELF。原实验在 Windows 准备源码后用 Linux 编译，换行、编译路径和工具链缓存可改变摘要，复跑应生成自己的凭据。

