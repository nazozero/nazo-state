# E 既有性能研究的中断后独立核验

只收取既有 GitHub Actions 结果并重新计算原始记录；没有重跑编译、服务或性能负载，没有修改任何产品分支、旧归档、阈值或统计规则。

## 完整性与实际状态

- continuation workflow `48771503867` / source `3bcc3bf09b58505022c013ff760a9115b0d59a50`：整体 **failure**；JSON、refresh、KNN-tail 三个 job success，Vector job 在 A/A 停止。
- Field follow-up workflow `48775901182` / source `02e473354eb5e83006e0ab71a7931edebffc254b`：整体 **failure**；refresh/rebuild 两个 job success，query job 在 A/A 停止。相同 source 的 Engine correctness workflow `48775900992` 是 success，不将其与性能结果混为一谈。
- 七份完整原 ZIP 的字节数及 SHA-256 均与 GitHub artifact API 的 digest 一致；五份新 ZIP 仅约 13 MB，未解压重复源码。两份旧 ZIP 原地只读继承。
- 独立 reviewer 核对 **1,580 次运行、92 个配对 case summary**，全部一致。其中性能窗口 1,072 次（644 AA + 428 AB），功能预检 508 次。不是 1,580 个独立语义测试，也没有把前一轮 308 条混入。
- 核对范围：每项 byte receipt；源树前后清单和 dirty 状态；实际 Cargo feature/profile；driver 和 server 身份回执；每条 stdout/stderr、原始 histogram、CPU ticks、RSS/PSS、执行顺序和计时下界；Field 完成信封、model digest 一致性、字段轮换及样本门；先从 raw 独立计算，再比较 archived summary。未执行归档内 harness。
- 没有归档 ELF 本体，因此仅核验构建与运行 hash 回执一致，未声称重新哈希实际 ELF。VM 的宿主独占仍没有证明。

## 来源及共同构建

所有七组基线均为 `3207c15d75d926846fde6d3e368d4de81a4dca3d` / tree `c91a238e945668baa3a291efc6ee47609bcacc4b`。不是最新 ff77 或 A 集成树性能证据。每个独立 runner 内两版沿同一绝对源码路径串行构建；统一 O3、LTO off、debug 0、CGU 128、jobs 2。

实际 core features：`fixed-clock,json,key-watch,persistence,probabilistic,search,timeseries,vector`；server：`default,probabilistic,sentinel,timeseries,vector`。这是冻结 3207 时的完整能力构建；不得用它代替后来新增命名 feature 的组合验收。

| 专项 | 精确产品候选 | AA case / AB case | 本轮运行 |
|---|---|---:|---:|
| JSON selection | `7f65b24ea6a9fffc1456b3972470570995577a36` | 9 / 9 | 268 |
| KNN prefix | `1395340ae7d4c9235f27a489a42c68c9feec4766` | 4 / 4 | 116 |
| Refresh boundary | `82be0d914b1e0bc52fde85115092fc92d6e21d09` | 6 / 6 | 196 |
| Vector row reuse | `6b5c298a979587d078bf95f0b7fe62221c20964a` | 8 / 0 | 148 |
| Field query | `db0c68e76888dfab9f7cb15ba19e027f4bb81852` | 10 / 0 | 220 |
| Field refresh | 同上 | 9 / 9 | 316 |
| Field rebuild | 同上 | 9 / 9 | 316 |

表中 AA case 数是实际完整执行数量，不等于全部通过。所有比值均为原定义的配对比值中位数，不是两组绝对中位数相除。AA 是有效性门，不能把它的容差直接称为 AB 接受标准。

## 可以交 A 做组合验收的两项

### JSON selection

9 格 AA 全部通过；AB 六对，每个 read 场景 6/6 吞吐提高。

| 场景 | 吞吐比 | CPU/op 比 | P99 比 | 样本边界 |
|---|---:|---:|---:|---|
| Native select | 1.718181 | 0.582089 | 0.745584 | 每次 > 80k ops |
| Native read | 1.094194 | 0.912293 | 0.896635 | 每次 > 11k ops |
| Embedded read | 1.178658 | 0.849438 | 0.758271 | 每次 > 32k ops |
| TCP read | 1.123978 | 0.879008 | 0.807623 | 每次 > 22k ops |
| Native write | 1.006421 | 0.994485 | 1.000000 | 约 6.2k～6.4k，P99 低于声明样本门 |
| TCP write | 1.002672 | 0.999805 | 1.014557 | 每次 > 56k ops |

TCP read 两进程总 CPU/op 比 0.884209，客户端单独为 0.975412；不是只把 CPU 成本转给客户端。普通 KV 三 surface 吞吐比分别 1.004313 / 0.996929 / 1.009579；Native KV measured PSS 比 1.021324，TCP write PSS 比 1.012479 等小幅反面保留。不能由本轮宣称普遍降低内存或持久化写提速。本轮普通 TCP write 不扩大为 Write/Sync 重开证据。

建议：产品提交可作为 A 的组合候选，继承原定向语义证据，待最新组合实际验收；不重复这份已完成面板。

### KNN prefix 的长窗口尾部后续

4 格 AA 全部通过；AB 四对，三项 KNN 都是 4/4 吞吐提高；固定 20 秒窗口，每格所有运行都超过 10k ops。

| 场景 | 吞吐比 | CPU/op 比 | P99 比 | measured PSS 比 |
|---|---:|---:|---:|---:|
| low-dim Hash Native | 3.510022 | 0.284928 | 0.301428 | 1.000780 |
| low-dim Hash TCP | 2.565921 | 0.380905 | 0.452228 | 1.004110 |
| near-N Native | 1.410764 | 0.708869 | 0.720857 | 1.030811 |
| ordinary Native KV | 1.002187 | 0.998071 | 1.033444 | 1.011965 |

TCP 两进程总 CPU/op 比 0.385035，客户端单独为 0.662734。ordinary KV 原始 P99 的绝对中位数 134.5 → 139.5 ns，配对比中位数为 1.033444；不能用这次较温和的结果覆盖前次尾反例。near-N PSS 约 +3.08% 也保留。达到 10k 只是本研究样本披露门，不是稳定尾延迟证明。跨节点只继承此前独立记录的有限语义比较，本轮没有新测跨节点吞吐。

建议：此前进入组合审查的意见得到新有效窗口支持，但仍由 A 最终组合门裁定。

## 暂缓的候选与真实反面

### Box 字段表示

Query follow-up 再次停在 AA：Hash n4096 / f1 P99 配对中位比 **1.1535704633**，超出原闭区间 [0.85,1.15]。本轮 query 没有 AB，不计算 Box query 收益。其余九格 AA 通过也不绕过原整面板停止规则。

Refresh 和 rebuild 的 AA 完整通过，但有真正 AB 反面：

- Refresh 面板普通 Embedded KV：吞吐 **0.950313×**、CPU **1.051234×**、P99 **1.041855×**，**六对全部更慢**。其 AA 合格，不能用 query AA 异常解释掉。
- Rebuild JSON f1：吞吐 **0.977725×**、CPU **1.023151×**、P99 **1.156863×**，**六对全部更慢**，每次 >20k ops。Hash f1 P99 也到 **1.116840×**。
- 正向结果保留：Hash rebuild f11 **1.060803×**，f64 **1.150824×**，均六对全快；JSON rebuild f64 **1.046133×**，同样六对全快。但后两项每次不足 10k，不能宣称稳定 P99 改善。
- Refresh 自身多为小幅变化：Hash f64 **1.017849×**、JSON f1 **1.018967×**；Hash f11 **0.994946×**，CPU **1.006918×**。不得把局部重建收益说成所有路径获益。
- 先前 f9/f11 临时分配峰值 280→384B 的反面仍由前记录保留；本次 process RSS/PSS 不替代分配峰值。

建议：不建议 A 当前整体采用 Box。后续应针对普通 Embedded 控制及单字段 JSON rebuild 的通用成本提出独立产品变化；不继续自动重跑同一有限 follow-up，不以放宽 P99 门获取 query AB。

### Refresh compilation boundary

六格 AA 全过。Embedded refresh **1.017698×** / CPU **0.985535×**，TCP refresh **1.011237×** / CPU **0.985816×**，优势较小；普通 Native KV **0.988665×**，六对全部更慢，CPU **1.011487×**；普通 TCP KV **0.985894×** / CPU **1.028790×**。普通 Embedded measured PSS **1.055540×**。低维 TCP KNN 约 3.4k ops/窗口，P99 只能诊断。

建议：不要作为普遍性能优化直接采用。可保持独立候选并检查其编译边界改变对普通完整路径的作用，不把上述小正向与明显 KNN 优化的收益合并归因。

### Vector row reuse

两版构建和功能预检成功；八格 AA 完整执行后停止。失败门：low-dim Native 吞吐 **1.0502782166×**，超出 [0.95,1.05]；ordinary TCP CPU/op **0.9287093686×**，低于 [0.95,1.05]。全为相同 baseline ELF 的 AA；没有 Vector AB，不能推断候选收益或回退。原失败保留，不触发自动 retry。

## 持久证据入口

- `README.md`：原始 run、历史证据链接、CAS 与原 ZIP 容器的区别，以及离线验证方式。
- `github-api-snapshot.json`：本轮读取的原 API run/job/artifact 状态。
- `manifest.json`：七个 GitHub artifact ID、原 ZIP size/SHA 及全部 4,507 个成员的路径、bytes、SHA。
- `members.tar.xz`：去重后的 2,374 个原样 member blobs；没有删减任何原 artifact 成员。
- `review/verify.py`：一次离线核对全部成员与 1,580 次运行/92 格摘要，不需旧绝对路径、不执行产品。
- `review/verify_zip.py`、`review/independent_base.py`、`review/archive_adapter.py`：数值复算器及只读成员提供器。
- `review/expected-summary.json`：直接 ZIP 独立审计的全部 92 格期望值，仅在从 raw 重算后比较。
- `validation/receipt.json`：本包独立验证的实际记录；完整逐对报告可由离线命令重建。

这份证据没有修改或重新执行旧实验，也没有自行发布评论、提交或推送。原产品候选和 PR 集成权限仍由主会话处理。
