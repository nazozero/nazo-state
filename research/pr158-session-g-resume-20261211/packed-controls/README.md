# Native TimeSeries packed · 普通路径独立控制面板

**状态：仅准备完成。** 已执行纯只读 preflight，16 项检查通过；没有编译、链接、启动产品或运行任何性能样本。主协议实验尚未完成时，不能把这些文件称为控制面板验收结果。

## 冻结对象

- 对照：`6d3a294a5842630c5371b8abed2e6cbaa12bdd24`。
- 候选：`8c6b5d27d3cb7fa3b68932164bafcab8c4f77fe6`。
- 复用主协议研究 `builds/{baseline,candidate}/manifest.json` 中已有完整功能产物，不重建产品、不重写或重定位原始 build manifest。
- Rust 1.100.0；O3 / LTO off / debug0 / CGU128。实际 Cargo JSON 必须保留原完整 core 八项、server 五项 feature 集合，两个产品臂在同一绝对路径构建后通过记录的 `git worktree move` 进行源码验证。
- 必须先看到主协议结果 `complete=true`、无 failure，再开始本面板。`--execute` 之前只生成计划；源码和 ELF 的运行前验收以真实主产物为准。

主 builder 的共享 `driver.rs` 实际 SHA256 为 `1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15`，与后续 cf95 runner 所用 driver 完全相同，因此没有补编或更换 oracle。`build.py` 也逐字相同。

主 study 工作树的旧共享 `run.py`（16,799 B，`ddedbcbf…`）没有后续 CPU=0 摘要修复，也没有 `source-v1`。本包装器保持该文件不变，直接调用已核验、来自不可变提交 `cf95c20ee92f00dc7ee46ec387b15a048a8bea16` 的 runner：

|输入|固定 SHA256|
|---|---|
|`pr158_session_g/run.py`|`061b30fc74c817b4c05b3cb70094d83dcded23d2a6ada03f2692c6c5b0a74aea`|
|`driver.rs`|`1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15`|
|`wal-bound-proof.md`|`8a0ae4665b622d9ebd5ee7a843767aaac6dbbe2994e08fe00ac6a104cdd231b5`|
|`pr158_performance/run.py`|`47353f98fddb3335b6b968111ab6a198772384f19a33133f3782be4b2b3a8820`|

本机输入位于此前已解压的证据目录；只复用上述执行代码和证明，不读取或合并 HLL/TopK 的任何测量结果。所有新观察进入独立输出目录。

## 固定 18 格与计量

Native、EmbeddedCommands 两个面，各跑 Memory、Write、Sync 三模式，每模式固定 `kv-get`、`kv-set`、`ts-range-regular` 三种负载，共 18 格。TS 固定 1,024 点，不调用私有跨节点传输。

每格四对同 ELF A/A，按 AB/BA/AB/BA 均衡顺序，1 秒；只有该格完整 A/A 通过，才执行四对对照/候选 A/B，1.5 秒。固定 seed 15813、至少 1,000 个 batch、每次最多 15 秒、四次预热；不运行极短 smoke。吞吐按真实 command 数计量；KV SET 一批包含两个不同值 SET，P99 为整批直方图分位数。

A/A 门：吞吐、CPU/command、RSS、PSS 的配对中位比 0.95–1.05，P99 0.85–1.15，边界包含。任何零/未知 CPU 比率保留该 pair，并令整个该指标未知；不删 pair、不补零，不做 A/A 偏差扣除。A/B 的不利配对、超容差 CPU/P99/PSS、样本/时间不足都原样保留。

即使 Native driver 的两个实际 ELF SHA256 完全相同，也只记录“同一机器码”这一事实，仍执行冻结的 Native 格，不外推其他配置或 EmbeddedCommands。

## WAL 与持久化边界

复用 source-v1 已证明的 KV SET 上界：setup 1 MiB、每 batch 256 B，WAL 总预算 512 MiB。固定四次预热后最多 2,093,052 个测量 batch。KV GET 为 setup 8,192 B、每批 0 B；TS regular range 沿用保守 setup 25,182,208 B、每批 0 B。

preflight 已读取两产品 Git 对象，确认整个 core `src` 树、Cargo.lock、Engine/普通命令/Session 路径与原 `3207` 证明基线对应对象完全相同。每次实际持久化观察仍必须核验 WAL magic、实际逻辑长度、按源码给出的字节上界、最终状态和退出重开 checksum。这里不声称物理断电证明或设备写放大。

若先遇到 WAL cap、15 秒或其他实际时间/样本限制，该格留作无归因结果，不放大容量后续跑。全部 A/A 通过时请求的计时间隔合计 360 秒；288 次 invocation 若都延长至 15 秒则为 4,320 秒，另加 setup、校验、重开和计量外开销。总预算 5,400 秒、每 stage 240 秒、每个 driver barrier 90 秒；预算不保证所有理论极慢情形完成。耗尽时保存实际断点，不自动重试。

## 执行命令

先让主协议研究完成。下面输出路径必须尚不存在；命令会取得既定同一个 `heavy.lock` 的非阻塞排他锁，并在整个面板期间持有。未取得锁会保留失败并退出，不与其他构建/测量并跑。

```bash
python /workspace/scratch/024e410a9d99/g-results/packed-controls/panel.py \
  --repo /workspace/scratch/024e410a9d99/nazo-state-g-study \
  --shared-run /workspace/scratch/024e410a9d99/g-results/offline-review/hll-restored/pr158-session-g-full-hll-restored/harness/tools/redis_compat/pr158_session_g/run.py \
  --protocol-output /workspace/scratch/024e410a9d99/g-packed-study-results \
  --output /workspace/scratch/024e410a9d99/g-packed-controls-results-v1 \
  --server-cpus 0 --client-cpus 2 \
  --lock /workspace/scratch/pr158-coordination/heavy.lock \
  --execute
```

若外层 shell 已经用 FD 9 持有同一个锁，在该命令加 `--lock-fd 9`；包装器验证 FD 与既定锁的 device/inode，并沿用该锁，不重新打开另一把锁，也不解除外层持有权。不要在持锁外层又使用不带 `--lock-fd` 的命令。Native/Commands 进程实际使用 server-cpus；client-cpus 只满足共享 runner 的互斥参数合同，本面板不启动 TCP client。

去掉 `--execute` 只生成计划，不读取尚未完成的主构建作为验收、不启动产品。若需重新做只读 preflight：

```bash
python /workspace/scratch/024e410a9d99/g-results/packed-controls/preflight.py \
  --repo /workspace/scratch/024e410a9d99/nazo-state-g-study \
  --shared-run /workspace/scratch/024e410a9d99/g-results/offline-review/hll-restored/pr158-session-g-full-hll-restored/harness/tools/redis_compat/pr158_session_g/run.py \
  --output /workspace/scratch/024e410a9d99/g-results/packed-controls/preflight.json
```

## 证据与失败保留

`result.json` 记录实际主产物/hash/source relocation、相同 Native ELF 判断、18 格进度、逐格独立复算和跳过理由。`runs/` 保留共享 runner 原始 JSONL、plan、每次 result、原始直方图、stderr 和重开记录；`commands/` 保留准确 argv、返回码、stdout/stderr 和时间。源码、语义、摘要复算、产物身份或子进程失败立即停止，保留 first failure 和全部部分观察。异常/取消会清理该 stage 自有进程组。

preflight 的 16 项是源码/哈希、调度、字节上界和合成摘要控制，加上真实 CLI plan-only 路径的无负载检查，不能计作产品正确性、持久化或性能通过。最终组合验收仍由 A 负责。
