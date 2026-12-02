# 固定 stock 原始矩阵的独立验收结论

**历史切片（保留原始记录）。** 正式计划的 1,274 个进程中，66 个有可重放的有效收据，1 个只有启动记录，1,207 个未启动。没有指标具备五对独立重复，stock 全矩阵性能证据在原切片时暂不能签收。2026-12-01 17:36:55 UTC 再查本地进程痕迹、不变 U 证据提交及 Issue #51 的交接，均未取得后续终态或最终配对导出。结论限于当前证据覆盖。

本页固定 2026-12-01 17:29:13 UTC 观察到的 66 份正式进程收据。候选为 `ce9613752e4dcde5eaca050302e612e53300a7e2`。U 的证据提交为 `9741ef6e76ea11ce9f7c009bc44e500a621c0aaf`。8 个计划文件与 6 个 observer 归档文件的 Git blob、SHA-256、字节数见同目录 `u-git-boundary.json`。

| 正式套件 | 注册 | 有效收据 | 已启动无收据 | 未启动 |
|---|---:|---:|---:|---:|
| core | 640 | 28 | 0 | 612 |
| durable-volume | 160 | 34 | 1 | 125 |
| observer | 4 | 4 | 0 | 0 |
| size | 120 | 0 | 0 | 120 |
| tuning | 80 | 0 | 0 | 80 |
| pipeline | 120 | 0 | 0 | 120 |
| open | 150 | 0 | 0 | 150 |
| **合计** | **1,274** | **66** | **1** | **1,207** |

旧 durable 目录有 160 项注册、0 次尝试。V 逐项核对迁至独立 ext4 卷前后的参数，去除存储路径差异后 160 行匹配。34 个已完成 durable 性能进程均具备 clean reopen oracle。这些收据覆盖同步返回后正常关闭再打开的语义。逐 ACK 崩溃和真实掉电各有独立的验收条件。

`durable-0034-r1-redis-changing_write-latency` 于 17:17:42 UTC 产生 `attempt.json`。以上快照时尚无终态收据；运行超时配置为 570 秒。core 的最后一份有效收据为 `core-0027-r3-nazo-mixed20-sampled`。两项原控制器的终态仍待 U 固定。缺少终态的行保留原身份与分母。

66 份原始收据全部通过哈希、运行配置、角色计数、原始延迟桶与 CPU 复核，操作或协议 oracle 错误数为 0。配对以部署、套件、负载、规模、角色、观测方式、seed 及重复序号为界。目前只有四种配置在同一重复内凑齐两臂，合计 28 个指标各有一对，8 个触发逐轮复核线。已注册五对中位数全部待定。例如原生四线程、4 KiB 同步替换的 r1 Nazo/Kevy 吞吐比 0.949079，低于 0.95。Redis/Valkey 单线程 4 KiB 同步写 r0 吞吐比 0.799363，写 P99.9 比 1.188620。各轮全量值见 `pairs.csv`。

core 28 份中的聚合／读／写 P99.9 达到十万样本分别为 9／7／4 份。durable-volume 的对应计数为 19／0／19。observer 四进程、每进程八阶段，独立核实所有 32 份模式与计数。观察开销诊断、定时阶段的角色达标结果及同一进程不同模式的读数各自保留。当前 U 最终 `stock-paired.csv`、完整 raw archive 及全计划完成率尚待交付。

## 从固定证据复核

`partial-originals.tar.zst` 包含两个未完成套件的原始计划、62 份原始收据及各收据声明的全部文件，以及一份只有启动记录的 `attempt.json`，总共 251 个成员。压缩文件 SHA-256 为 `4f5148b1b51e94fec0898fa33237da175ed531a17980c204537fbce163d1cb73`。U 的四个 observer 重复归档、计划档案的 Git 身份见 `u-git-boundary.json`。

解包 V 的部分归档至一个空目录，再将 U 四个 `observer-r*.tar.zst` 解包至该目录下的 `observer/`。使用候选提交的干净检出、U 的固定压缩计划目录以及新建的输出目录执行下列命令。此过程仅读取证据。原始快照与归档重放的六个派生结果已逐字节比对。

```sh
python3 -B verify.py \
  --frozen-root "$candidate_checkout" \
  --plan-dir "$pinned_plans" \
  --runs-root "$unpacked_originals" \
  --output-dir "$derived_results"
```

归档与复核范围见同目录 `partial-originals.json`、`observer-archive.json` 及逐 ID 的 `attempt-inventory.csv`。

后续验收需要 U 提供原控制器终态或可绑定 Git 的最终原始收据，留存失败与未启动行。每套件的归档可通过 `archive_check.py` 复核；待发布 `stock-paired.csv` 后，以 `u_crosscheck.py` 核对每轮比值、样本资格、五轮中位数及审核线，以 `process_crosscheck.py` 核对逐行分母、成本、角色与窗口。U 与 V 未完成的交接可在 [Issue #51 固定交流](https://github.com/nazozero/nazo-state/issues/51#issuecomment-7319348465) 核查。

## 最终签收补充（2026-12-02）

U 已固定 `fff6756337cc5f4d91c8997403ef7134c0d4d9d7`，V 对其证据不完整结案签收。此前 `unstarted` 仅为切片无启动原件，最终 1,207 个 ID 的实际启动/退出状态未知，另 1 个有启动记录但最终状态未知。66 有效、1,208 缺终态、0 合格五对。原件字节散列一致，复用既有 V 原件级重放；新增计划与最终导出交叉核对见 [final-signoff.json](final-signoff.json)，执行限制和完整裁决见 [总报告](../../REPORT.md)。历史未完成表不作为当前物理状态。
