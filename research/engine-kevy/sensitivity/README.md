# 63c27c6 原生短对照

同一批实际 ELF 的普通 4 KiB 覆盖单键 Store::mutate 实例均为 1,642 字节、424 条指令。消去地址并用 ELF 重定位解析间接调用后，指令序列、操作数和已解析调用名一致。这排除了该函数新增指令作为解释。调用者、实际地址、随机落点与运行时状态仍可不同，P99 回退原因未确定。用 `python3 instructions.py /eng/base-accept /eng/final1-accept /tmp/new-mutate` 重算。[反汇编定位与结果](instructions/comparison.json)

固定基线 `726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63`，候选 `63c27c6d0ec4bc9d240355889f85066121b46ede`，竞品官方 Kevy Embedded 7.0.0。两格各三臂，每个观察模式都执行六个排列，72 个独立进程全部通过。用相同 `acceptance-closed` 公共 API 夹具，Rust 1.100.0，Edition 2024。计划在实验前冻结。 [计划及实际 ELF 指纹](evidence/plan.json)

## 四调用者、65,536 键、4 KiB 覆盖、256 分片

`base-a` 和 `base-b` 是同一 ELF 的两个独立进程标签，拥有相同固定的工作和种子。每进程仍使用默认安全散列独立抽盐。下列比分是六组组内比值的中位数。

| 指标 | Final1 中位数 | Base A 中位数 | Base B 中位数 | Final1/A | Final1/B | 同 ELF B/A |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 吞吐 Mops/s | 2.280 | 2.245 | 2.308 | 1.001 | 0.973 | 1.015 |
| CPU ns/op | 1,634.1 | 1,666.2 | 1,654.3 | 1.002 | 1.014 | 1.000 |
| RSS KiB | 1,071,408 | 1,071,390 | 1,071,462 | 1.000 | 1.000 | 1.000 |
| PSS KiB | 1,070,014.5 | 1,069,950.5 | 1,070,015 | 1.000 | 1.000 | 1.000 |
| P95 ns | 2,746 | 2,890 | 2,827 | 0.961 | 0.974 | 0.965 |
| P99 ns | 10,515 | 9,387 | 9,687 | **1.143** | **1.242** | 1.027 |
| P99.9 ns | 34,351 | 30,759 | 29,919 | 1.080 | **1.209** | 1.012 |

旧格吞吐 0.9455×（0.8260–1.1688），CPU/op 1.0467×。新格的两组无逐次计时吞吐比分均高于 0.95 门槛。同 ELF 负对照吞吐范围 0.9082–1.3069，说明这些轮的吞吐比受较大运行变动影响。两组 P99 中位数都超过 1.10，Final1 对 Base A、B 分别只在 1/6、2/6 轮领先，Base B 参照的 P99.9 也过门失败。无逐次计时吞吐反例未稳定复现，尾部仍阻止此格取得无回退结论。负对照不能单独给出尾部源级归因。 [逐轮及范围](evidence/seven-metrics.csv) [前次固定格](evidence/previous-256.csv)

## 四调用者、8,192 键、整数 tx2、单分片

64B 是夹具的 `--payload` 配置。Nazo 实际操作 `i64`，Kevy 用官方整数命令作用于相同逻辑数值。比较的是成功的原子 +1/-1 和逐键净变化，延迟和吞吐的一个操作是一整笔两键事务。

| 指标 | Final1 中位数 | Base 中位数 | Kevy 中位数 | Final1/Base | Final1/Kevy |
| --- | ---: | ---: | ---: | ---: | ---: |
| 吞吐 Mtx/s | 5.113 | 5.178 | 0.758 | 0.997 | 6.820 |
| CPU ns/tx | 625.9 | 613.2 | 1,737.5 | 1.008 | 0.362 |
| RSS KiB | 10,180 | 10,196 | 11,906 | 0.996 | 0.855 |
| PSS KiB | 8,736.5 | 8,781 | 10,512 | 0.993 | 0.831 |
| P95 ns | 2,380 | 2,339 | 48,447 | 1.023 | 0.049 |
| P99 ns | 8,895 | 8,663 | 56,367 | 1.027 | 0.158 |
| P99.9 ns | 22,919 | 22,247 | 118,527 | 1.005 | 0.206 |

候选对生产基线七项中位数均在回归门内。对 Kevy 七项均为六轮全胜。旧 256 分片格 Final1/Kevy 吞吐 140.49×，绝对吞吐为 22.813/0.162 Mtx/s。本轮单分片比分收敛至 6.820×，绝对吞吐为 5.113/0.758 Mtx/s。256 分片的官方 `atomic_all_shards` 每笔取全部分片的写锁。单分片使用官方 `atomic`，只取一把。Nazo 也从多个分片调整为共享一个分片锁。两项变化及不同运行批次同时存在，倍率仅适用于对应工况，不用于任意事务及冲突形状。 [Kevy 多分片实现](https://docs.rs/crate/kevy-embedded/7.0.0/source/src/ops_atomic_all.rs) [Kevy 单分片实现](https://docs.rs/crate/kevy-embedded/7.0.0/source/src/ops_atomic.rs)

## 资格与复现

每进程 32,768 次预热，吞吐阶段 1,048,576 次，逐笔延迟阶段 524,288 次。每个线程精确完成四分之一，全键 oracle 无错，P99.9 至少 100,000 个样本。资源用无计时阶段的全进程采样峰值，含夹具、数据、引擎和工作线程。四调用者及同进程观察开销都限制在 10,12,14,16,18。五个逻辑核对应五组可见 SMT 核，宿主排他性未验证。cgroup 无 CPU quota、未 throttling。 [全部逐轮](evidence/rounds.jsonl) · [七项绝对量及配对](evidence/seven-metrics.csv) · [分观察模式](evidence/by-observer.csv)

重放用 `bash research/engine-kevy/sensitivity/replay.sh /path/to/new/stage`。命令从冻结 Git 树创建 src 副本并用 locked release 构建双方的原验收 ELF，不依赖当前工作区的引擎修改。需要 Rust 1.100.0、已缓存 Cargo 依赖、Python 3、taskset 和 readelf。使用具有同样 CPU 编号或已调整 affinity 的 Linux。也可直接复用 `/eng` 中已固定的二进制，由 `sensitivity.py freeze /eng /eng/new` 生成新计划，再执行 `sensitivity.py run /eng /eng/new`。对照旧轮时，把原 `combination/rounds.jsonl` 作为 `summarize.py` 的第二个参数。 [固定旧数据 SHA-256](evidence/previous-source.sha256)
