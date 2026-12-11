# A 独立接收复核：B sorted-set pop 9282c53e

审查完成时间：2026-12-11 11:55:56 UTC（北京时间 2026-12-11 19:55:56）。审查者：会话 A 的独立只读复核代理。

## 接收结论

**可以将独立提交 `9282c53e288455277cdcaee80ec9246690f9c3bf` 纳入 A 的组合候选。没有发现需要阻止合流的生产语义问题，也没有发现把恢复写入、返回值处理或校验移出目标性能循环的做法。该结论不等于全局性能最终验收。**

独立 pop 对大集合的 Native 与 TCP Memory 吞吐、CPU 和本实验定义的尾延迟有稳定收益；完整原始数据与发表统计相符。普通 Native 控制项接近持平。仍须保留三项未决：持久化正 pop 的有效采样、普通 TCP 控制项、最终 profile 与组合版本的 RSS/性能复核。特别保留 Sync min k8 的负向观测，不能把它删掉或宣布已经消除。

仅采用上述 pop 提交。**不采用 `ab91cbfbacecb87ceab32cf4c63e83002dab3a88` 的 list/skip 候选**，该候选的 range k128 退化不属于本次可接收成果。

本次没有执行编译、测试二进制、性能 workload、网络 workload，没有获取 heavy lock，没有修改 GitHub、任何工作树、Git index 或 HEAD。只读分析产物保存在本目录。

## 1. 对象、原始证据与可重算性

| 对象 | 独立核对结果 |
| --- | --- |
| 基线 | `3207c15d75d926846fde6d3e368d4de81a4dca3d`，tree `c91a238e945668baa3a291efc6ee47609bcacc4b` |
| pop 候选 | `9282c53e288455277cdcaee80ec9246690f9c3bf`，tree `314b4dba5aea00605f5f5cb8b1f57aa0572b0999`；唯一 parent 是 3207 |
| 实验 run / job | `48764764701` / `149913526972`；GitHub job API 为 completed / success，所有已执行步骤 success |
| workflow carrier | `842b5bf006f5b744da26f079663ae3074ea21950`，分支 `research/pr158-session-b-benchmark-20261211` |
| 原始 artifact | `16515441000`，9,508,827 bytes，2,809 ZIP entries |
| 原始 ZIP SHA256 | `0cde5a7b117900dc3f583f10f2dcc16dd8b16a77cbb9bd3d65d62dbefdd792ea`；本地文件、GitHub artifact API、B 评论一致；全部 ZIP CRC 通过 |
| 全实验记录 | 1,380 performance cells + 12 allocation cells；22 份 summary 全部从原始 JSONL 重算一致 |
| 本次 pop 范围 | 700 performance cells + 8 allocation cells；708 格的 source head/tree、source-file digest、manifest digest、ELF 标识与冻结构建逐格对应 |
| 源码闭包 | 基线 513、pop 515 个产品源码文件由实际 Git blob 重算 SHA256，零不匹配；完整 before/after 文件映射分别 2,416 / 2,418 项完全相同 |
| 顺序与覆盖 | A/A 4 轮、A/B 6 轮；70 个 case/panel schedule 均有相等的 AB/BA 次数；实际行顺序、样本格数与计划一致，无异常点删除或 A/A 相减 |

原始 ZIP 位于 `/workspace/scratch/651d6a022ed6/evidence/remote-pop-skip-48764764701.zip`。`audit_pop.py` 直接读取 ZIP、Git blob，核对所有 summary、TCP histogram 和 CPU 派生量；`verify_identities.py` 补核 708 格来源、顺序和旧 core-test 记录。

两次 GitHub job-log API 读取均返回 `Transport closed`，因此没有宣称看过完整远端 job console。独立取得的 job 状态、artifact digest、原始 ZIP 内 build.log/build.jsonl 和逐格记录足以支持本文明确限定的结论。ZIP 未携带性能 ELF 本体；其记录标识链核对通过，不应表述为本次重新 hash 了这些远端 ELF。

主要可追溯链接：

- [B 协作评论 7618513931](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7618513931)
- [原始实验 run](https://github.com/nazozero/nazo-state/actions/runs/48764764701)
- [独立 pop 提交](https://github.com/nazozero/nazo-state/commit/9282c53e288455277cdcaee80ec9246690f9c3bf)
- 本目录 `github-jobs.json`、`github-artifacts.json`、`b-comment.json` 保留实际 API 响应。

## 2. 生产语义审查

提交只修改 `src/native/sorted_set.rs`，新增两个测试文件，更新 source manifest。生产改动局限于 `pop`：仍逐行解码整个 packed zset；记录保留前缀或后缀的边界；在完整校验之后，精确分配 header + 保留字节并一次复制。复杂度仍是完整扫描加必要复制，没有将数据结构改为旁路索引，也没有延后校验或写入。

具体审查结论：

- `Pack::open`、逐行 `next`、`pack.done()` 均保留；count=0 和全部弹出也校验所有行、NaN、长度与 trailing bytes。损坏的未选中后缀仍然报错。
- min 使用后缀，max 使用前缀；split 在每行完整读完后记录。count=0、count>=total、空/缺失 key、单行、`usize::MAX` 均保持 Keep/Delete/Put 分类与返回顺序；max 的结果反转保持原有行为。
- 不重新排序、不去重、不归一化已有原始行；非规范排序、重复 member、`-0.0/+0.0` 的 bit pattern、无限值均按原语义保留。`append` 的 u32 长度转换不再作用于保留行，但这些行的长度已经由同一个 u32 解码器读出，不增加可接受表示。
- 新容量 `6 + kept.len()` 不大于原始合法输入长度。header count 原本来自 u32，延后 `write_header` 不改变可达错误优先级。
- Native `edit`、transaction、ZADD 恢复、TTL、no-evict、WATCH 和 WAL 代码未改。持久化后端仍走原生存储同一更新路径，不增加后台工作或只对测量提供特殊分支。
- 测试中保留的 `original_pop` 函数体，经机器比较与 3207 的旧函数体完全相同，只有名字不同。该 oracle 比较返回 score 的原始 bit、完整编码字节、Change 类型/expiry、错误 kind 和文本。

### 正确性证据边界

新测试包含所有保留切片、长 member、空输入/单行、过大 count、非规范顺序与重复、各截断位置、错误类型、超长编码、count mismatch、quiet/signaling NaN。生命周期测试通过 NativeBackend 同一接口检查 ByteStore 和 Write/Sync 的原始 bytes、精确 deadline、no-evict、WATCH、zmpop 选 key 顺序、最终 key 删除及 reopen。持久化测试受 `fixed-clock` gate 控制；该 feature 在 Cargo.toml 中蕴含 persistence，未发现模块关闭时引入未门控持久化符号。

独立检查了 B 已存在的旧执行记录：`candidate-core-tests-v1` 的 test ELF 来源为 `b49ee6a25bb2eeb06fe07afdc2b2fd759168d381`，其三个 pop 源码/测试文件与 9282 逐字节一致；重新 hash 本地 ELF 为 `21da2ce6d21fcfc8dd14d96035f7c5826d2718986e9c67cf25e043eb2b8e4fec`，与 manifest 和 run receipt 一致。原始 `pretest-0.log` 显示 **8 passed / 0 failed / 230 filtered out**，包括新增的五项 pop 测试。没有把这一记录升级为“9282 exact-head 全套 CI 已通过”。本目录保存该原始 log、test manifest 与核对 receipt。

远端原始 ZIP 另包含 pop Memory / Write / Sync 的真实服务端 RESP2 与 RESP3 正确性记录，全部 passed；Write/Sync 实际执行 ACK 后 SIGKILL 再原生 reopen，并比较全部 sorted rows/scores、DUMP、absolute TTL、no-evict。其 `native_raw_bytes_verified` 明确为 false；wire 记录不能替代原始 packed byte oracle。SIGKILL reopen 证明的是本次进程故障场景，未执行掉电或磁盘故障注入。

## 3. 实际构建与测量合同

实际 release profile 为 **Rust 1.100.0，O3，LTO off，debug 0，CGU 128，jobs 2，incremental 0**。Cargo build.jsonl 的实际产物与 manifest 一致。完整默认 server build 没有 `--no-default-features`：core 实际启用 `fixed-clock,json,key-watch,persistence,probabilistic,search,timeseries,vector`；server 为 `default,probabilistic,sentinel,timeseries,vector`。Native probe 链接的是该完整服务构建生成的 core rlib。它与最终仓库默认 ThinLTO、CGU1、debug1 release profile 是不同证据层。

Native 性能测量使用 ByteStore；持久化 Native 有生命周期正确性证据，但本实验没有独立 Native Write/Sync 性能 panel。TCP 使用真实服务端 Memory/Write/Sync 模式。

CPU 范围和 workload 核查：

- 正 pop 的 Native 周期包含实际 ZPOP、每个返回 member/score 的验证、真实 ZADD 恢复，以及返回 Vec 释放。没有把恢复写入挪到测量窗口外。整个测量循环使用 process CPU clock。
- TCP 固定 16 cycles/pipeline，正 pop 为 32 commands/pipeline；共同 Rust 客户端核对完整 RESP bytes。服务端 CPU 在 ready/finished 活跃进程屏障之间读取。另由原始 client CPU 与 adapter CPU 重算总 CPU/command，不只观察服务器。
- Native count-zero 只有 ZPOP0；TCP count-zero 还包含一次不改变数据的 ZADD。两者各自做同 workload 的 A/B 合法，但不能直接比较绝对吞吐，也不能把 Sync count-zero 收益称为 fsync 写加速。
- 所有 pop member 实际为 **32 bytes**。Native case ID 中 `large32768` 是通用 driver 的未使用 list 参数，不代表 pop member 有 32 KiB。
- 一次性 fixture 准备、warmup、最终全量校验和 reopen 在计时外，双方一致。测量是完成命令周期的成本，不是包含进程启动到关闭的生命周期 CPU。
- Native batch=1 的 P99 是完整周期延迟；TCP P99 是 16-cycle pipeline 的完成延迟，均是 closed-loop，不是每命令或 open-loop 饱和尾延迟。原始 TCP histogram 的桶数总和和 nearest-rank P99 全部重算一致。
- allocation 使用独立带计数器 ELF；performance ELF 不带该计数器。分配量是 malloc/realloc 的请求字节累计，不是驻留内存。

## 4. 性能重算结果

以下均为六组 A/B 的 **candidate / parent 配对比率中位数**。吞吐大于 1 更好，CPU/P99 小于 1 更好；没有用 A/A 扣除结果。完整 35 个 pop/控制 case 保存在 `pop-cases.tsv`，每对原值在 `verification.json`。

### 主要目标与普通控制

| 路径 / case | 吞吐比 | CPU/command 比 | P99 比 | 解释 |
| --- | ---: | ---: | ---: | --- |
| Native min k4096 | 3.3435 | 0.2991 | 0.3082 | 六对吞吐均提升，A/A 三指标在声明范围 |
| Native max k4096 | 2.9698 | 0.3367 | 0.3550 | 六对吞吐均提升，A/A 合格 |
| TCP Memory min k4096 | 1.7724 | 0.5645 | 0.5857 | 全过程 server+client+adapter CPU 比 0.5673 |
| TCP Memory max k4096 | 1.6750 | 0.5977 | 0.6172 | 全过程 CPU 比 0.6000 |
| Native min k8 / max k8 | 1.4166 / 1.4771 | 0.7059 / 0.6771 | 0.7093 / 0.7092 | 小型集合已有收益 |
| TCP Memory min k8 / max k8 | 1.0718 / 1.0696 | 0.9333 / 0.9341 | 0.9522 / 0.9456 | 全过程 CPU 比 0.9425 / 0.9441 |
| Native GET control | 0.9989 | 1.0010 | 1.0000 | 配对吞吐范围 0.9917–1.0223 |
| Native SET control | 0.9946 | 1.0055 | 1.0000 | 四对低、两对高；配对吞吐范围 0.9871–1.0092 |
| Native mixed50 control | 1.0031 | 0.9968 | 1.0000 | 配对吞吐范围 0.9962–1.0411 |
| Native queue8 control | 1.0061 | 0.9940 | 1.0074 | 配对吞吐范围 0.9899–1.0143 |

所有 Native 与 TCP Memory 目标 case 的 A/A 中位数满足预声明界限：吞吐/CPU ±5%，P99 ±15%。大集合 Native 每格有数千周期；TCP Memory k4096 parent 约 200–226 pipelines、candidate 313–399 pipelines，虽然超过 100 的最低门槛，仍不能把少量 tail 点称为高精度尾延迟证明。本实验**没有普通 TCP GET/SET 控制 panel**。

### Write、Sync 与 WAL 上限

| 模式 / case | 吞吐比 | 服务端 CPU 比 | P99 原始比 | 证据判断 |
| --- | ---: | ---: | ---: | --- |
| Write min k8 | 1.0343 | 0.9624 | 0.9956 | 每格约 2,663–2,808 pipelines，A/A 合格 |
| Write max k8 | 1.0285 | 0.9667 | 0.9574 | 每格约 2,688–2,813 pipelines，A/A 合格 |
| Write min k128 | 1.1254 | 0.8867 | 0.9236 | 全部停在 679 pipelines，实际约 193–220 ms，未达 400 ms |
| Write max k128 | 1.1012 | 0.8924 | 1.0108 | 全部停在 679 pipelines，实际约 199–226 ms，未达 400 ms |
| Sync min k8 | **0.9593** | 0.9592 | **1.5937** | parent 30–66、candidate 39–67 pipelines；不得删除负向结果 |
| Sync min k128 | 1.0159 | 0.9795 | 1.2273 | parent 18–53、candidate 12–55；A/A 吞吐/CPU 失格 |
| Sync max k8 | 1.0264 | 1.0069 | 0.7284 | parent 26–64、candidate 14–65；A/A 吞吐/P99 失格 |
| Sync max k128 | 0.9919 | 0.9996 | 0.9667 | parent 13–48、candidate 11–46；A/A 吞吐/P99 失格 |

Sync 正 pop 的所有 A/A、A/B 格都少于 100 pipelines。min k8 的单对吞吐比范围 0.9023–1.3856、P99 比 0.4503–3.0444，且 A/A P99 中位数 0.8460 已超出 0.85 下界。数据不足以判定稳定回退，也不足以宣称该路径无实质回退。其余三个正 pop Sync case 的 A/A 失格更明显。必须保留全部原始结果并进行有足够样本的后续配对验收。

WAL cap 的实际实现是预先估计预算：`value_bound = 6 + k*44 + 512`，setup 为其四倍，正 pop 每 cycle 为其两倍，pipeline 有 16 cycles，预算 128 MiB，另扣 2 个 warmup pipelines。重算所有 pop TCP 格后，k8 cap=4,818，k128 cap=679，zero 与 Memory cap=100,000，全部匹配原始记录。Write k128 的 cap/duration limitation 在 A/A、A/B 全部保留，未为了满时长额外制造 WAL。

该上限是保守的计划字节界限，**不是实际 WAL 文件尺寸测量**；成功测试目录随后删除，raw 中没有保存实际 WAL bytes。不能报告“实测 WAL 始终低于 128 MiB”。保持此预算可分成多个独立 store 窗口，或在声明可控磁盘预算后增长采样；不能把 cap 提前结束的结果当作完整时窗尾延迟。

### 分配与驻留内存

独立 allocation ELF 的完整周期计数：

| case | alloc calls/cycle | realloc calls/cycle | requested bytes/cycle |
| --- | --- | --- | --- |
| min k1 | 5 → 4 | 0 → 0 | 170 → 164 |
| min k4096 | 4 → 4 | 16 → 0 | 819,224 → 360,480 |
| max k4096 | 4 → 4 | 16 → 0 | 819,224 → 360,480 |
| zero k4096 | 1 → 0 | 15 → 0 | 458,744 → 0 |

这与“避免无用输出重编码及 Vec 连续增长”的机制一致，且恢复 ZADD 的分配仍被计入。不是通过省掉结果或持久化动作节省成本。

RSS 未呈现同样一致的下降。Native queue8 配对 RSS 中位数为 +218 KiB（比率 1.0465），GET +56 KiB，SET +90 KiB；Native min/max k4096 为 +100/+80 KiB。queue8 的测量前差异已经是 +242 KiB，两个 k4096 目标的增量在测量前后相同，说明不能直接归因于测量循环中的增长，但也不能直接擦除为噪声。TCP Memory min/max k4096 为 -64/+156 KiB，后者同 ELF A/A 本身为 +174 KiB。Native RSS 包含 driver/model；目前只支持分配请求降低，**不支持整体驻留内存 Pareto 已证明**。需在最终组合 profile 下核对 RSS/PSS、启动/fixture/steady window 与 ELF 映射差异。

## 5. A 合流路径与最终门槛

只读观察到 A `HEAD=7aa1006c1c60f911cd13991a335a3922bc1f7a5b`；三个 pop 源码/测试路径与 3207 完全相同，未见生产合流冲突。可单独引入 9282 的生产改动和两个测试文件。`docs/convergence/source-manifest.json` 应从组合后的实际树重新生成，不能覆盖成候选的 3207 派生清单。

建议 A 将其标记为“独立 pop 已通过接收复核，进入组合验证”，并保留以下验收条件：

1. 组合 exact-head 的功能/正确性/feature matrix 与新 pop tests 成功，确认 A owner、D Lua 和 F 修复合流后仍走同一个原生事务与持久化路径。
2. 默认最终 release profile 上的 Native 与 TCP paired A/A、A/B；包含普通 GET/SET/mixed 控制。不能把本次 O3/LTO-off/CGU128 结果外推为 ThinLTO 结果。
3. Write/Sync 正 pop 补足实际时长与样本，保持 native WAL/ACK/reopen 合同，逐格记录 cap、实际 WAL bytes 和 reopen 结果；正视 Sync min k8 现有负向观测。当前数据不宣判该路径回退，也不宣判通过。
4. 组合 CPU 与 RSS/PSS 再核对。当前 allocation 改善可接收，驻留内存的最终判定仍开放。

无需为这些待补验证撤销已成立的静态语义和大集合收益证据，也不能用已成立部分代替全局验收。review 的机器检查 `issues=[]` 表示证据完整性检查通过，不表示所有性能 gate 已通过。

## 6. 本目录交付清单

- `verification.json`：22 个 summary 重算、逐 case 配对原值与比率、A/A 资格、样本/限制、source/profile/correctness 记录。
- `identity-receipt.json`：708 格 source/build/ELF 记录链、70 个平衡 schedule、旧 core-test ELF 与源码比较、A 合流路径与 RSS 前后记录。
- `pop-cases.tsv`：35 个 pop/控制 case 的精简比较表。
- `audit_pop.py`、`verify_identities.py`：可重复的只读复核脚本。
- `existing-core-pretest.log`、`existing-core-test-manifest.json`：先前 8 项 core 测试的原始证据副本，明确非 exact-9282 全套 CI。
- `github-jobs.json`、`github-artifacts.json`、`b-comment.json`：本次获取的实际 GitHub 响应。
