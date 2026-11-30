# 长尾证据独立复核

**独立复算通过，未发现原始收据、样本资格、窗口或配对算术的不一致。** 审查在
24/24 正式进程完成后进行，没有编译、运行引擎或重跑崩溃测试，也没有修改根 README。
本次直接读取每个进程原始 stdout、登记计划、HDR 桶和逐次内存观测；没有使用已有
`qualified-tail-steady-v2/independent-review.json` 作为判定依据。

机器结果在 [tail-independent-audit-v1.json](evidence/tail-independent-audit-v1.json)。

## 已独立重建的项目

| 项目 | 结果 |
| --- | --- |
| 原始进程与配置 | 24 个唯一进程、60 个 worker；逐项对应计划、argv、实际 config、相邻配对顺序、退出码与原始 stdout。全部 exit 0、stderr 空、无 incomplete 标记。 |
| 活跃延迟样本人群 | **96 个**非空角色 × request/API 人群，各自在本进程达到 100,000；范围 **100,000–222,583**。48 个空人群保持 null。没有跨进程或跨角色凑样本。 |
| HDR | 从每个原始桶的正计数和有序上界重建总样本、P95、P99、P99.9 与 max。采用 `ceil(q × N)` 排名，和所用 hdrhistogram 7.6.0 源码一致；所有结果相符，保留 3 位有效数字的桶精度。 |
| 实际工作与 oracle | **5,771,202** 次成功请求，其中 **171,202** 次是达到个人门槛后的延伸请求。按每 worker 实际循环次数和角色相位重算读、写、事务；变更数等于单写加两倍事务。逐份核对 full-payload live/clean-reopen 成功字段。 |
| 共同停止 | 所有 threshold ordinal 唯一；每 worker 满足 start ≤ threshold ≤ common stop ≤ observed stop ≤ end ≤ CPU end。最后登记门槛的 worker 恰好完成 N 次。共同停止后的尾段被保留。 |
| CPU 与窗口 | process CPU/op、worker CPU/op 都使用实际完成请求数；worker CPU 求和、吞吐与 CPU 的不同墙时分母、平均核数、两个 drain 定义全部重算一致。 |
| RSS/PSS | 从 **113,315** 次原始观测分别取最大值，与每个进程 reported peak 完全一致；逐次起止位于 CPU 窗口内，最终样本在 worker joins 后，before 不混入峰值。 |
| 配对结果 | **12 个 cell、276 项指标**逐项从原始两进程值重算，与 pairs.json 一致。单轮的 min/median/max 都只是同一个观测，不增加重复性证据。 |
| 身份 | 直接读取实际两个 ELF、原 build.json、两棵源码树并计算 SHA-256。baseline 生产输入与固定 `af3f425c13d345e168eddb91dec60ee53baee237` Git 对象一致；candidate 三个持久化文件与冻结 S1 一致。两者 harness、编译器及构建环境相同。 |

四调用者共同停止后的 drain 占比中位数为 **0.001668%**，最大 **0.004845%**；
全部进程最大绝对 drain 为 **1.895 ms**。每个进程的最大实际内存采样间隔介于
**23.643–45.535 ms**。采样峰值仍可能漏过两次观测之间的瞬时尖峰。

## 四调用者 request P99.9：改善与退化均保留

每一行都来自有独立样本资格的一个 baseline 进程和一个 S1 进程。单位为 ms；
比值为 S1 / baseline。单调用者、API 边界以及全部 P95/P99 比值保存在审计 JSON。

| workload | 载荷 | 角色 | baseline P99.9 | S1 P99.9 | 比值 |
| --- | --- | --- | ---: | ---: | ---: |
| changing_write | 64 B | write | 10.133503 | 10.731519 | 1.059014 |
| changing_write | 4 KiB | write | 18.022399 | 12.484607 | 0.692727 |
| mixed50 | 64 B | read | 1.697791 | 1.827839 | 1.076598 |
| mixed50 | 64 B | write | 12.918783 | 12.328959 | 0.954344 |
| mixed50 | 4 KiB | read | 2.007039 | 2.035711 | 1.014286 |
| mixed50 | 4 KiB | write | 12.550143 | 14.172159 | 1.129243 |
| mixed_tx | 64 B | read | 2.471935 | 2.361343 | 0.955261 |
| mixed_tx | 64 B | write | 16.203775 | 19.578879 | 1.208291 |
| mixed_tx | 64 B | transaction | 14.999551 | 18.153471 | 1.210268 |
| mixed_tx | 4 KiB | read | 2.873343 | 3.133439 | 1.090520 |
| mixed_tx | 4 KiB | write | 15.499263 | 17.186815 | 1.108879 |
| mixed_tx | 4 KiB | transaction | 15.310847 | 17.547263 | 1.146067 |

这些是每源、每 cell 一轮的探索性长尾观察。样本资格不等于跨轮重复确认。快调用者
贡献更多延伸请求，两个源的实际总工作量和权重可以不同；不能与 v1 fixed-work
合并。基准没有强制两键跨物理分片，也没有把 clean reopen 变成断电或完整故障
恢复复验。当前长尾结果不改变 S1/S2 已有的拒绝决定。

## 保留源码与重跑方式

本次执行的独立 Python 程序已完整保存为
[tail-independent-audit-v1.py](evidence/tail-independent-audit-v1.py)，只增加了
`--out` 参数以避免覆盖原结果。该文件实际重放成功，生成
[tail-independent-audit-replay-v1.json](evidence/tail-independent-audit-replay-v1.json)；
与首份独立审计相比，除 `reviewed_utc` 外所有字段、每个结果和输入哈希完全相同。
脚本 SHA-256：
`1630a05decb64b6cb15b6e032aad11eedca2a61df2a05d53c43a186d781c2be6`。

在本次原环境，从仓库根目录重跑严格身份审计，须指定不存在的新输出文件：

```sh
python research/persistence-sync-concurrency/evidence/tail-independent-audit-v1.py --out /absolute/new-tail-independent-audit.json
```

该严格程序使用收据中的原绝对路径，并直接读取实际 ELF、build.json、源码树及
固定 Git 对象。本次确实完成了这些检查。归档仅收入 `evidence/**`，没有额外收入
主测量 ELF 或整个工作树；离开原环境须另供原对象及对应路径才能重验这些字节。
重新构建的结果应另外记录身份，不能声称仅凭归档又验过原实际 ELF。

在 `research/persistence-sync-concurrency` 下解包 `evidence.tar.xz` 后，可用保留的
通用审计器复算原始收据、HDR、内存、窗口与配对。它不要求重新运行引擎：

```sh
python package_evidence.py unpack
python review_results.py --matrix-only \
  --matrix evidence/qualified-tail-steady-v2/00-mixed_tx-t4 \
  --matrix evidence/qualified-tail-steady-v2/01-changing_write-t1 \
  --matrix evidence/qualified-tail-steady-v2/02-mixed50-t1 \
  --matrix evidence/qualified-tail-steady-v2/03-changing_write-t4 \
  --matrix evidence/qualified-tail-steady-v2/04-mixed50-t4 \
  --matrix evidence/qualified-tail-steady-v2/05-mixed_tx-t1 \
  --out evidence/tail-portable-recheck.json
```

本次实际核验的 ELF SHA-256：

- baseline：`807e009159a6406eefcce9e8078a3a7a26db41a194664c59273e9945c03444aa`
- S1：`a8d1ee8922e28f0235ed1caa19bdbf771aff5c2f52fad277d7ace56ce2d4455b`
