# 证据复算与独立重跑

本目录对应 #49 的 S3/S4 研究。结论见 [REPORT.zh_CN.md](REPORT.zh_CN.md)，完整数值见 [RESULTS_TABLES.md](RESULTS_TABLES.md)。没有默认启用候选，也没有将一次新跑出的数据替换为本轮原始回执。

## 1. 不执行引擎即可核验交付

在本研究分支的仓库根目录执行：

```sh
python3 research/parallel-batched/verify_artifacts.py
```

此命令只读两个压缩归档及源码，不执行任何归档 ELF，不恢复数据库，不修改原结果。它核对：

- `artifacts/manifest.json` 中的压缩大小与 SHA-256，以及各归档内 `CONTENT_MANIFEST.json` 的每个文件。
- 八个性能构建的 Rust 1.100.0 回执与实际未 strip ELF 字节，包括普通 Store 和 cold probe。
- 96过程同ELF screen、105过程相邻 screen、57过程合格 tail 的原始 stdout、计划、实际操作分母、CPU与内存算术、完整配对比例。
- 从原始直方图以整数 ceil 秩重新计算全部已有分位，单独统计合格总体。

该入口可在不同绝对目录运行，原 receipt 的命令与路径原样保留。它将记录的数据库目录和原 argv 比较，不要求重建原机器路径。它重放冻结的纯数值验证器；原独立审计和证明 JSON 也一并归档，不能把这个便捷入口称为另一轮独立实验。

其它审计器最初在测量机器上额外核对实际 ELF/源码路径，因此可能要求原绝对路径仍存在。不要修改原回执来适应新目录，也不要对多ELF结果调用单ELF `verify.py`：后者按 engine 名合并身份，会丢失 S3/S4 区别。

## 2. 归档结构与范围

| 交付 | 内容 |
|---|---|
| `artifacts/evidence-data.tar.xz` | 原始过程回执、计划、直方图、内存样本、诊断 trace、独立审计、构建日志、完整源码快照、测试和故障记录、继承校验回执 |
| `artifacts/evidence-binaries.tar.xz` | 实际性能 ELF、冻结的最终故障 actor、诊断共享库、隔离同步程序、明确单列的官方 Kevy 历史正确性 probe |
| `artifacts/manifest.json` | 两个归档的大小/哈希、成员数、遗漏说明和历史 actor 可用性 |
| `patches/s4-admission.patch` | S4 相对 S3 的生产准入条件与专用故障调度；不改变共同性能热循环 |

大体积、可重新生成的性能 WAL/snapshot 图像及 Cargo target 中间文件不重复归档；小故障图像和官方 Kevy 反例图像保留。Cargo 依赖由 lockfile 固定，归档不是 vendor 镜像。旧 #64/#66/PR #65 原始归档仍由原 issue/PR 提供，本归档包含逐一继承验证；没有用新数据替换旧负结果。

所有性能构建是 Rust **1.100.0 (0ef1bc386 2026-11-09)** / Edition 2024。唯一历史 Kevy 崩溃反例为 Rust 1.100.1，放在 `binaries/kevy-semantic-1.100.1/`，仅证明正确性反例，不参与性能比较。早期 `faults-v1` 若原 ELF 已被构建覆盖，manifest 明确说明不可用；其原始回执不伪装成最终 actor，最终七模式重放另有固定 ELF。

## 3. 固定源码与构建

| 对象 | 固定身份 |
|---|---|
| 原版 baseline | `af3f425c13d345e168eddb91dec60ee53baee237` |
| S3 生产实现 | `828c736c8e73a80f69ba1bb2c41c1189484290e5` |
| S3 共同两调用者 harness | `71945c8986be4186feaaa574800bea22a69847cf`；生产源码未变 |
| S4 | `research/49-dual-wal-batch-admission` 分支及单列 patch；实际测量输入逐文件哈希在 S4 build receipt |
| 官方 Kevy | `kevy-embedded=7.0.0`，关闭默认 features，`core,persist`，`AppendFsync::Always` |

在同一仓库创建 baseline/S4 worktree；将下面路径换成自己的绝对目录。所有构建器与 runner 共用一个 timing lock，编译和实测不能交叉运行。`cargo +1.100.0` 仍可能受环境 `RUSTC` 影响，先消除自定义 wrapper 并显式指定实际编译器：

```sh
rustup toolchain install 1.100.0
export RUSTC="$(rustup which --toolchain 1.100.0 rustc)"
unset RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER
git worktree add ../baseline af3f425c13d345e168eddb91dec60ee53baee237
git worktree add ../batched origin/research/49-dual-wal-batch-admission

python3 research/parallel-batched/build.py --source /absolute/baseline --target /absolute/build/base
python3 research/parallel-batched/build.py --parallel --target /absolute/build/s3
python3 research/parallel-batched/build.py --source /absolute/batched --parallel --target /absolute/build/s4
```

构建器会把共同 harness 放入选定 checkout；baseline 的生产源码仍为原版。S3/S4 构建必须选择 `--parallel`，原版不得选择不存在的实验 API。相邻比较同时保存三个 ELF 的源码、编译器、环境、features及哈希。实际跑出的 ELF 哈希通常受路径/编译环境影响；新构建应生成自己的 receipt，不把它冒充已归档 ELF。

## 4. 完整引擎无探针矩阵

正式结果写到真实持久文件系统。本机 `/workspace` 是 ext4，`/tmp` 是 tmpfs；不得把 tmpfs I/O 结果称为持久收益。CPU编号应根据实际 allowlist 选择，不推断物理核独占性。

以下先准备105过程计划；确认本地路径后，在完全相同命令末尾追加 `--execute` 执行一次。输出目录不得有旧尝试，失败保留并显式命名新尝试，不覆盖或自动重试。

```sh
python3 research/parallel-batched/adjacent.py \
  --variant base:nazo:/absolute/build/base/build.json \
  --variant s3:nazo_parallel:/absolute/build/s3/build.json \
  --variant s4:nazo_parallel:/absolute/build/s4/build.json \
  --variant kevy:kevy:/absolute/build/base/build.json \
  --cases changing_write:4:4096,mixed20:4:4096,mixed_tx:4:4096,changing_write:1:64,changing_write:1:4096,changing_write:2:64,changing_write:2:4096,mixed20:2:64,mixed20:2:4096 \
  --passes throughput --operations 2000 --keys 1024 --shards 256 \
  --repetitions 3 --seed 490168 --cpus 0,1,2,3 \
  --out /persistent/results/adjacent-screen
```

吞吐/CPU pass 无逐操作时钟，preload和完整初值验证不计入窗口。每调用者到达配额后继续真实工作，直到共同停止；分母是全部实际操作，包含尾部在途完成。主采用门固定为三轮主目标吞吐均提高、中位至少+5%、CPU/op配对中位回退不超过5%，并保留原计划的守卫。

三轮四变体采用相邻轮换，并非完整 Latin 位置平衡。每个过程使用自己的 RandomState；相同工作 seed 不意味着相同 shard 拓扑。

## 5. 合格尾部与其它对照

用相同四个 `--variant` 和全新目录，把 cases 限定为 `changing_write:4:4096,mixed20:4:4096,mixed_tx:4:4096,changing_write:2:4096,mixed20:2:4096`，指定 `--passes latency --minimum-samples 100000`；其余规模/seed/CPU不变。计划是57过程，各角色独立达到样本门，未跨轮合并。Kevy自动从 `mixed_tx` 排除，因为本次不宣称其跨分片未ACK恢复合同相同。

尾部结果用于量化已固定 S3/S4 的行为，不用于拿有逐次时钟的吞吐挽救失败的正式采用门。普通 Store 守卫见 `memory_guard.py`，完整生命周期矩阵与12过程 checkpoint内存观察见 [`../parallel-cold/README.md`](../parallel-cold/README.md)。每种研究使用自己的 plan/build/receipt，不跨 cohort 拼出未实际测量的配对。

同步诊断见 [`diag/README.md`](diag/README.md)。同窗 `q=S/N`、`L=D/S`、`O=D/W` 满足 `N/W=O/(qL)`；探针有已观察到的排名扰动，不能用于主性能排序。当前设备隔离复测使用继承的 `sync_control`，原源与命令保存在 `methods/device` / `device/gate`。

## 6. 正确性、收尾与限制

完整用例、故障调度、已冻结 actor 及精确结果见 [FINAL_CORRECTNESS.zh_CN.md](FINAL_CORRECTNESS.zh_CN.md)与 [`../parallel-faults/README.md`](../parallel-faults/README.md)。S3的两调用者独立完成与S4的三调用者批次独立完成是不同性质，不能用后者替换前者。

本轮所有性能测量在原 timing lock 下完成。最终阶段曾有仅排锁的报表任务等待；没有删除旧锁或终止未知进程。确认本轮所有性能过程和12过程专项都已明确退出后，纯报告、后续正确性和归档改用 `/tmp/nazo-state-round5-finalization.lock` 串行收尾；未借此运行新的性能实验，原始时间窗不变。`--lock` 只控制研究任务的互斥，不改变引擎或 syscall 故障调度。

进程退出、受控 syscall 返回与合成错误不是物理断电。RSS保留窗口/生命周期口径，PSS是采样峰值下界。三轮的方向和范围反映本次环境，不构成生产设备收益保证。
