# Session G — 18 + 6 普通路径独立复算结论

首次实际独立复算 **7,271 checks、0 errors、exit 0**。没有运行后修正 verifier，没有重跑主协议 347,170 项验证；只导入 Python 标准库，未调用 producer 的 summarize。完整四对、原始观测关联及所有不利方向保存在外部证据 independent-controls.first.json。

## 验收计数

| 面板 | AA 格 | 有效 AB | AA 未决 | 原始 row / histogram | 退出后重开核验 |
|---|---:|---:|---:|---:|---:|
| Native / EmbeddedCommands 18 格 | 18 | 14 | 4 | 256 | 168 |
| KV-only TCP 6 格 | 6 | 3 | 3 | 72 | 48 |

两面板所有已执行 AB 均满足原样本/时间/正指标有效性要求。7 个 AA 未通过格没有执行 AB；所有原始 AA、跳过理由和固定顺序都保留。总计 328 条 raw row、216 次退出后重开。

共用 8 个 baseline/candidate 实际 ELF 路径在同一 heavy.lock 下各重哈希一次，和主独立构建身份一致。完整源/Cargo/feature/profile 关联继承主证明，没有再次扫描源码或运行主复核。锁在 verifier 退出后已经释放。

## 必须保留的反面

| 格子 | 吞吐 candidate/base | CPU/command | P99 | 原门不利项 |
|---|---:|---:|---:|---|
| commands / memory / ts-range-regular | 0.98856355 | 1.00961766 | 1.21380481 | p99_us |
| commands / write / kv-set | 0.90999891 | 1.09488845 | 1.62399657 | commands_per_second, cpu_ns_per_command, p99_us |
| tcp / write / kv-get | 0.89176557 | 1.09515731 | 1.11742493 | commands_per_second, cpu_ns_per_command |

Commands / Memory / TS-range 的 P99 约升 21.38%；Commands / Write / KV SET 吞吐约降 9.00%、CPU/command 约升 9.49%、P99 约升 62.40%；真正 KV-only TCP / Write / KV GET 吞吐约降 10.82%、server CPU/command 约升 9.52%。不能据此声称普通路径无损或整体帕累托优化。

这些是固定四对观察，没有置信区间或物理主机独占证明。不同 ELF 的有效 AB 只是受控比较的准入条件，不能仅凭该标志断言单个私有协议函数导致了其他路径变化。

## Native 身份相同负控

Native 两臂实际 ELF SHA256 完全相同，7 个有效 Native AB 全部是**同机器码负控**。吞吐、CPU、P99、RSS/PSS 的观察差异不能归因为产品变化；观察到的“加速”也不是算法成果。没有用这些差异校正其他格、扣除 A/A 偏差或合并样本。

## 全部有效 AB 配对中位数

表中为四个 candidate/control 比率的中位数，不是 pooled median 的比值。P99 为完整批次；KV SET 每批两条命令。

| surface / mode / workload | 同 Native ELF | commands/s | CPU/command | P99 | RSS | PSS |
|---|---|---:|---:|---:|---:|---:|
| native / memory / kv-get | 是，负控 | 0.999576 | 1.004696 | 1.045455 | 1.006100 | 1.007456 |
| native / memory / kv-set | 是，负控 | 1.051048 | 0.967334 | 0.931034 | 1.007042 | 1.008608 |
| native / write / kv-get | 是，负控 | 1.032943 | 0.976566 | 0.995868 | 1.004445 | 1.005377 |
| native / write / kv-set | 是，负控 | 1.043117 | 0.966642 | 0.853988 | 0.986196 | 0.983408 |
| native / write / ts-range-regular | 是，负控 | 1.028875 | 0.984093 | 0.948644 | 1.016441 | 1.019169 |
| native / sync / kv-get | 是，负控 | 0.997229 | 1.008957 | 1.090909 | 0.991125 | 0.989269 |
| native / sync / ts-range-regular | 是，负控 | 1.047449 | 0.954684 | 0.929264 | 0.995263 | 0.994480 |
| commands / memory / kv-get | 否 | 0.999758 | 0.989299 | 0.986380 | 0.803828 | 0.789854 |
| commands / memory / kv-set | 否 | 0.965015 | 1.038238 | 1.042892 | 0.808464 | 0.794801 |
| commands / memory / ts-range-regular | 否 | 0.988564 | 1.009618 | 1.213805 | 0.818303 | 0.807516 |
| commands / write / kv-get | 否 | 0.989871 | 1.003997 | 1.068315 | 0.808755 | 0.796598 |
| commands / write / kv-set | 否 | 0.909999 | 1.094888 | 1.623997 | 0.790760 | 0.777304 |
| commands / write / ts-range-regular | 否 | 0.991031 | 1.028771 | 0.910199 | 0.795657 | 0.784728 |
| commands / sync / kv-get | 否 | 1.002355 | 0.997978 | 0.972566 | 0.793288 | 0.780339 |
| tcp / memory / kv-set | 否 | 1.064842 | 0.962390 | 0.912882 | 1.029735 | 1.032249 |
| tcp / write / kv-get | 否 | 0.891766 | 1.095157 | 1.117425 | 1.037085 | 1.039886 |
| tcp / write / kv-set | 否 | 1.030596 | 0.992123 | 0.887323 | 1.016885 | 1.018168 |

## 全部未决格

| 格子 | AA 失败指标 |
|---|---|
| native / memory / ts-range-regular | p99_us |
| native / sync / kv-set | p99_us |
| commands / sync / kv-set | cpu_ns_per_command |
| commands / sync / ts-range-regular | p99_us |
| tcp / memory / kv-get | cpu_ns_per_command |
| tcp / sync / kv-get | commands_per_second, cpu_ns_per_command |
| tcp / sync / kv-set | commands_per_second, cpu_ns_per_command |

Native/Commands 的 Sync KV SET 和部分 TS-range，以及 idle TCP 的 Memory GET、Sync GET/SET，仍不能作 AB 性能结论。不能把未测格计为“没有回归”。

## Idle、资源和持久化范围

18 格中共享 driver 的 KV-only setup/final/reopen，以及新增六格 TCP，均无 TS/TopK/HLL 请求或数据，补足了主协议面板先 seed TS 的 KV 控制缺口。但 full-feature 默认构造器仍建立空能力协调状态，不能据此宣称 feature-off、零分配或已实现全部按需初始化。

Native/Commands 采整个嵌入式进程；TCP CPU/RSS/PSS 仅是服务进程，没有 client 或整机总量。RSS/PSS 降低不代表已知 heap/代码页原因，没有 smaps 拆分。216 个 Write/Sync 退出后重开 checksum 保持一致，WAL 逻辑字节符合 source-v1 上界。原 runner 随后删除临时 WAL，不能将缺失 body 冒称仍可逐字验证，也不等于掉电保证。

## 可复现运行

等待全部计时结束并使用同一 heavy.lock。--check-bodies 只应在无计时工作时执行；同一轮按实际路径缓存 body 哈希，两个控制面板共用 ELF 不重复读。主独立证明直接复用，不重新运行主实验或主复核。输出必须是新路径，首次结果不会被覆盖。

```bash
flock -n /workspace/scratch/pr158-coordination/heavy.lock \
  taskset -c 6-8 python3 -B /workspace/scratch/024e410a9d99/g-results/packed-controls-review/verify.py \
  --controls-root /workspace/scratch/024e410a9d99/g-packed-controls-results-v1 \
  --controls-root /workspace/scratch/024e410a9d99/g-packed-idle-tcp-controls-results-v1 \
  --products-root /workspace/scratch/024e410a9d99/g-packed-study-results \
  --protocol-review /workspace/scratch/024e410a9d99/g-results/packed-review/independent-review.first.json \
  --check-bodies \
  --output /workspace/scratch/024e410a9d99/g-results/packed-controls-review/reproduction.json
```

## 一次外部证据保存

机器清单 archive-plan.json 已列新主协议、18 格、6 格所有必保留目录和 raw 元数据，以及 **10 个唯一 ELF 内容 / 14 个逻辑别名 / 526,400,760 B**。使用 tar hardlinks 或别名索引一次存储每个 ELF 内容，保留原逻辑路径和 raw manifests。可在打包读取时流式核验既有 SHA，避免额外预先扫描主原始 data。

必保留：commands stdout/stderr/argv/退出码；所有 rows/每次 result/histogram；协议兼容与 transport 的请求/答复原文件；四套构建原 manifests/Cargo JSON/logs；source-evidence 中的 source-manifest/Cargo metadata。source-evidence 是证据元数据，不能因目录名含 source 被误排除。

生产源码和已发布 harness 直接用 Git 精确 refs，不归档 repo/worktrees/source、target、依赖缓存、编译器或旧四 CI ZIP。旧 shared runner 的本机路径虽位于旧 HLL artifact 解压目录，其执行源码可直接从 cf95 Git ref 取得，不能因此重新打包旧实验。

外部包省去源码/harness 后，重现主严格 verifier 前应通过原生 Git materialize 原 pin 对应文件/源树，并恢复 ELF 别名。不可改写 raw manifest 伪造原构建位置。本控制 verifier 自带路径 remap，并复用已经保存的主独立证明。

本目录 README、brief、复算脚本和归档清单适合 Git；完整首次独立报告、原始记录和实际 ELF 保存在一次外部证据中。

