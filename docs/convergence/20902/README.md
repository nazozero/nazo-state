# F 20902 · #81 组合候选的最小性能回归

被测候选为 `89df60b57653f0ac139e5770e752e524cf85a49d`，直接父提交为 `ce9613752e4dcde5eaca050302e612e53300a7e2`。本目录保存在独立证据分支。测试使用两个冻结版本的源码和 ELF。全部数字来自此次新运行。

**Memory TCP GET 的逐条计时组触发回归复核。** P95 为父版本的 1.1591 倍，P99 为 1.1125 倍，均有 4/6 轮变差。该观察模式下吞吐为 0.8728 倍、合计 CPU/op 为 1.1198 倍。按冻结合同，组合候选不能获判最小面板无回归。原生三个单元、Memory SET 和正常 ext4 Sync SET 的主指标中位数均在界限内。此结果供 C 和 U/V 使用；#76 的独立验收仍使用原 SHA。

## 六组配对中位数

分子为组合候选。每行的两个版本各用六个独立进程。按配对先算比值，然后取中位数。CPU 为原生进程或客户端加服务端的每操作 CPU。Memory 的无逐请求时钟和全量时钟分开列出。Memory 的 RSS/PSS 为客户端加服务的采样峰值；Sync 的 RSS/PSS 为计时结束后的两进程读数之和。

| 工作负载与观察方式 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | P99.9 |
|---|---:|---:|---:|---:|---:|---:|---:|
| 原生单键读 | 1.0376 | 0.9654 | — | — | — | — | — |
| 原生单键更新 | 1.0140 | 0.9858 | — | — | — | — | — |
| 原生静态双键事务 | 0.9798 | 1.0131 | — | — | — | — | — |
| Memory GET64，无逐请求时钟 | 1.0844 | 0.9539 | 1.0011 | 1.0010 | — | — | — |
| Memory GET64，逐条计时 | 0.8728 | 1.1198 | 1.0035 | 1.0041 | 1.1591 | 1.1125 | 1.0778 |
| Memory SET64，无逐请求时钟 | 1.2100 | 0.8277 | 1.0020 | 1.0023 | — | — | — |
| Memory SET64，逐条计时 | 1.1500 | 0.8733 | 0.9961 | 0.9956 | 0.9279 | 0.9408 | 0.9799 |
| ext4 Sync SET64，逐条计时 | 1.0437 | 0.9398 | 1.0009 | 0.9937 | 0.9298 | 0.7733 | 样本不足 |

[全部六轮比值、两臂绝对中位数、范围和不利轮](ratios.csv) · [冻结阈值](../../../acceptance/criteria.json) · [主机与文件系统](host.json)。逐对吞吐中位数低于 0.95、CPU/op 或内存高于 1.05、合格尾部高于 1.10 时复核。

## 原始观察和适用范围

* 原生共 36 个进程，两臂各 3.3 亿次操作，末值总和全部吻合。静态事务 5/6 轮变慢。单键更新 R4 的吞吐/CPU 为 0.697/1.434，候选先运行，CPU 每操作 19.181 ns，基线 13.373 ns。[方法与全部原生不利轮](native/README.md) · [每臂原始时间和校验](native/native-raw.jsonl)
* Memory 共 48 个独立客户端/服务进程组，每组预热 4,096 次，测量 114,688 次。每组 8,192 个键的最终值和固定工作量校验均通过。24 个延迟进程各自达到角色 P99.9 的 100,000 条门槛。GET P95 在候选先、后运行的两个子组均越线。SET 无逐条时钟的 R5 吞吐/CPU 为 0.342/2.655；逐条计时的 R6 三个分位为 3.564/1.745/1.582。一轮的异常不能用另一轮抵销。[每进程实数](wire/network-processes.csv) · [原始 HDR、stdout 和 stderr](wire/wire-raw.tar.xz)
* 固定工作量驱动沿用的总耗时字段设有 1 秒下限。本次有四个进程触及下限。每臂仅有一个工作线程且维护调用为零，因此统一用操作数除以原始工作线程实测耗时。原始字段和进程 CPU 观察窗口推得的吞吐均保留。此修正影响单轮比值，四个工作负载/观察模式的吞吐配对中位数相同。
* Sync 在独立的 ext4 目录实际逐条改写 64 字节值，共 98,304 个已确认写入。12 个进程组的即时读取及重开读取均正确。包括种子在内，每份 WAL 均为 8,193 帧、786,536 字节，逐帧长度、CRC 和完整值相符。SHA-256 均为 `ae3ed9e32a7f15d5616753f31d613965e9fb080397b1c0948da7cb8db2b20c3f`。R3 的 P99 为 1.211 倍，R6 为 0.237 倍。每臂的 8,192 条样本单独用于 P95/P99。[Sync 方法](sync/SYNC_METHOD.md) · [有序延迟和逐臂 WAL 收据](sync/receipts.tar.xz)
* 所有计时在同一 guest 内按实验锁串行，组内交替前后顺序。物理 CPU 独占、隐藏配额和底层介质缓存状态未知。逐轮波动和顺序敏感性限制源码归因。该最小面板检验组合性能；跨引擎、物理掉电、泛型独占对象重开及 U/V 原验收沿用各自合同。

## 从已交付收据复核

从本目录在 Linux 上执行以下命令。第一步分解并逐项复核 Memory HDR，第二步从 Sync 有序纳秒重算分位数，最后从各组的独立实数重建本页六轮比值表。新运行所需源码、锁文件和构建指令见原生、Sync 方法及 wire/reproduce-wire.sh。

~~~sh
set -eu
work=$(mktemp -d)
mkdir "$work/wire" "$work/sync"
cp wire/plan.json "$work/wire/"
tar -xf wire/wire-raw.tar.xz -C "$work/wire"
tar -xf sync/receipts.tar.xz -C "$work/sync"
python3 -B wire/audit_wire.py "$work/wire" --verify-dir wire/verify --stock wire/stock
python3 -B sync/check_receipts.py "$work/sync/out"
python3 -B review.py --native native/native-raw.jsonl --wire "$work/wire" --sync "$work/sync/out" > "$work/ratios.csv"
cmp ratios.csv "$work/ratios.csv"
~~~

同一 `Cargo.lock` SHA-256 为 `9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02`。Rust 为 1.100.0，Edition 2024。两份 release 服务 ELF SHA-256 分别为 `0fbfb64d49ff960214e28e863bb10d13472a161302a5a0a44e726d2b0b53f675` 和 `91d6c0980d6ad67f7063c6ffd819224d79ff2be510fe42bb880fee899e01f61c`。[原生构建身份](native/native-identity.json) · [Memory 运行前固定的计划](wire/plan.json)
