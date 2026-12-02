# 持久化后端研究

基线 `a0ead81b6e58f243c315f75be253226454466e3d`，并继承
`research/c-durable-history` 的四路 V3 恢复校验。Rust 1.100.0，Edition 2024。

## 对外合同

公开 API、输入、逻辑结果、绝对 TTL、原生借用、跨键原子提交、同步后发布和 ACK。
已经完整确认的数据损坏测试要求恢复拒绝打开。提交返回 I/O 错误后禁止继续调用
用户读取回调。结果不确定的事务在重开后可以完整存在，也可以完整缺失。

## 路径

- **原 WAL** 每笔事务记完整变更，用现有自然合批与 checkpoint。四路 WAL
  提供独立同步与精确历史依赖检查。
- **命令 AOF** 对完整写入保留事务效果，对续期和取消过期只编码键及绝对期限。
  恢复先应用命令，再判断最终期限，防止新期限存活而旧期限已经过期时丢掉值。
  单文件与四路构建保持各自的逻辑格式身份。任意用户回调仍须记录结果，恢复不重跑回调。
- **物化写时复制** 用 redb 5.0.0 的 B+tree 保存当前值和期限，采用两阶段持久提交及开库完整性检查。
  一个原生多键事务通过同一个持久根发布。
  直接提交和自然合批使用同一格式。批次只收集已经入队且持有相关数据锁的调用者。
  直接状态加速开库的前提是已确认状态能通过校验，开库仍需把有效值恢复成原生对象。
  单独文件的索引键须有与 Rust `Eq` 一致的稳定无歧义编码。

正式对照使用官方 Kevy Embedded 7.0.0 的 `AppendFsync::Always`。
WAL 与 AOF 保持原生公开 API 调用和相同分片预算。Kevy 的跨键错误和恢复合同
未建立等价证据，跨键原子混合面板仅包含 Nazo 后端。

## 复现

```sh
cargo +1.100.0 test --locked --release --workspace --all-features
cc -O2 -fPIC -shared -Wall -Wextra research/durable-backends/fault_sync.c -ldl -o /tmp/nazo-fault-sync.so
NAZO_BACKENDS_EIO_LIBRARY=/tmp/nazo-fault-sync.so \
  cargo +1.100.0 test --locked --release --all-features --test persistence_backends \
    -- --ignored --exact failed_sync_preserves_atomicity_and_closes_admission

export CARGO_TARGET_DIR=/path/to/scratch/target
cargo +1.100.0 build --locked --release --features parallel \
  --manifest-path research/parallel-batched/Cargo.toml --bin parallel-batched-bench
cp "$CARGO_TARGET_DIR/release/parallel-batched-bench" /path/to/scratch/backends-driver
python3 research/durable-backends/screen.py --root /path/to/scratch \
  --output results.csv --rounds 4 --operations 256 --seed 744221 \
  --arms nazo_parallel nazo_parallel_aof nazo_cow nazo_cow_batched kevy \
  --cases write-4x4096 mixed-4x4096 ttl-4x4096
python3 research/durable-backends/summarize.py results.csv
```

用新目录，每臂相同任务量，配对共享随机 seed，平衡执行顺序。工作集 512 键，
随机 16 字节键、随机值体和便于完整校验的版本头。运行前和重开后逐键校验整个值。
吞吐、CPU 和 RSS/PSS 使用非逐笔计时轮，P95/P99 使用独立逐笔计时轮。
P99.9 要求每个进程的每类操作有至少 100,000 个有效样本。
文件空间报告逻辑大小和实际分配块。干净重开记录从构造开始到可读的墙上时间。
本轮三台 Linux 容器使用同类 AMD EPYC 和 workspace overlay，资源与宿主差异按容器分列。

## 已验证的取舍

- **四路命令 AOF 为采用候选。** 4 KiB TTL 短测的 CPU/op 为 35.80 µs，四路 WAL
  为 44.65 µs。分配空间为 2.25 和 6.25 MiB，干净重开为 5.36 和 8.91 ms。
  这轮吞吐分别为 2,337 和 2,417 ops/s。命令减少了编码和提交字节，仍然需要同步。
- **物化 COW 的自然合批保留为对照。** 四调用者 4 KiB 写入从 506 提升到 1,108 ops/s，
  同一面板的四路命令 AOF 和 Kevy 分别为 1,924 和 1,920 ops/s。对 512 笔固定
  覆盖的独立诊断中，直接 COW 进入同步调用 1,024 次，合批 COW 为 506 次。
  最大同步并发均为 1。COW 在这个对照中的 PSS 也更高。
- **COW 未通过损坏验收。** 像 WAL 一样要求已确认数据损坏时返回错误。ACK 后杀进程，
  损坏最新值的页面，对双阶段构建连续复测十次，十次都开库成功并恢复了两个旧值。
  单阶段试件也出现开库成功。该负例独立保留，运行
  `cargo +1.100.0 test --release --all-features --test persistence_backends -- --ignored --exact acknowledged_cow_page_damage_is_rejected`
  可触发验收拒绝。COW 与采用候选隔离。
- **当前文件格式均由显式构造函数选择。** WAL、单路命令 AOF 和四路命令 AOF 的磁盘
  身份彼此区分。COW 直接和自然合批使用同一种状态文件。

8192 笔 4 KiB 续期的三轮对照中，四路命令 AOF、四路 WAL、Kevy 的吞吐分别是
2,109、1,938、1,912 ops/s。分配空间分别是 3.41、35.43、4.16 MiB。干净重开
分别为 8.51、40.21、14.79 ms。两种四路日志都复用每路一次同步的提交机制。
采用候选独立工作区为 `D:/self/nazo-command-aof`（`research/c-command-aof`）。
它保留经过验证的命令 AOF 与 V3 恢复校验，COW 与该候选分开验证。
纯 AOF 构建复测通过 145 项 release 测试和单独的同步故障注入。
较短的 2048 笔续期复测中，四路命令 AOF 为 1,742 ops/s，Kevy 为 1,995 ops/s，
分配空间为 2.43 和 4.00 MiB，重开为 5.81 和 12.54 ms。
对应源码和 ELF 哈希在 `results/source-adopter.sha256` 与 `results/elf-adopter.sha256`。

[指标表和逐轮来源](results/summary.md) · [Release 和同步故障注入](results/tests-and-fault.txt)
· [COW 静默回退的十次复验](results/repeated-cow-corruption.txt)
