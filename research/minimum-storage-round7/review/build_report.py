#!/usr/bin/env python3
"""Render decision tables directly from audited observations; no new measurements."""
import json
import statistics
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SUMMARY = json.loads((ROOT / "results/c1-storage-and-engine/summary.json").read_text())
INDEX = {(r["job"], r["map"], r["phase"], r["kind"]): r for r in SUMMARY}


def row(job, mode, phase, kind="batch"):
    return INDEX[(job, mode, phase, kind)]


def paired(a, b, field="ns_per_op"):
    ratios = [x / y for x, y in zip(a[field]["rounds"], b[field]["rounds"])]
    return statistics.median(ratios), sum(x < 1 for x in ratios), len(ratios)


def main():
    cache = []
    for key in ["u64", "bytes16", "bytes64", "bytes256", "bytes1024"]:
        job = f"map-fold-{key}-owned64-n65536-batch"
        reuse = row(job, "filtered", "natural_build")
        recompute = row(job, "recompute", "natural_build")
        ratio, wins, rounds = paired(reuse, recompute)
        cache.append(f"| {key} | {recompute['ns_per_op']['median']:.3f} | {reuse['ns_per_op']['median']:.3f} | {ratio:.4f} | {wins}/{rounds} |")
    complete = []
    selection = [
        ("u64", 65536, "mixed50", "u64，50%读/50%更新"),
        ("bytes256", 65536, "read_miss", "256B，负查询"),
        ("bytes1024", 65536, "read_miss", "1024B，负查询"),
        ("bytes256", 65536, "tx2", "256B，双键事务"),
        ("bytes256", 111411, "tx2", "256B，较高容量压力，双键事务"),
    ]
    for key, n, phase, label in selection:
        job = f"engine-fold-{key}-owned64-n{n}-batch"
        base, candidate = row(job, "baseline", phase), row(job, "filter", phase)
        ratio, wins, rounds = paired(candidate, base, "cpu_ns_per_op")
        complete.append(f"| {label} | {base['cpu_ns_per_op']['median']:.3f} | {candidate['cpu_ns_per_op']['median']:.3f} | {ratio:.4f} | {wins}/{rounds} |")
    tails = []
    for mode in ["baseline", "filter"]:
        r = row("engine-fold-u64-owned64-n65536-tail", mode, "mixed50", "tail")
        tails.append(f"| {mode} | {r['p95_ns']['median']:.1f} | {r['p99_ns']['median']:.1f} | {r['p999_ns']['median']:.1f} | {r['p999_ns']['min']:.0f}–{r['p999_ns']['max']:.0f} |")
    lazy = []
    for mode in ["cached", "lazy"]:
        job = "map-fold-u64-owned64-n114688-batch"
        replace, churn = row(job, mode, "replace"), row(job, mode, "churn_new")
        lazy.append(f"| {mode} | {replace['ns_per_op']['median']:.3f} | {replace['table_bytes']['median']/1048576:.3f} | {churn['ns_per_op']['median']:.3f} |")
    report = '''# Q 第七轮：最低必要存储成本与完整路径取舍

## 1. 执行决定

**继续以 Baseline 的成熟 inline SwissTable 为通用起点。保留 resident hash 缓存和 absent-only 惰性插入；六处完整 hash 预过滤没有通过通用默认方案的完整路径门。**

这轮没有发现需要新建数据结构、定位目录、颜色 arena、排列证书或缓存策略层的理由。可直接给 F 的成果是：把“真正删除了什么工作”与“是否改善完整吞吐、CPU、内存和尾延迟”分开核实，并保留当前 Baseline 已经正确实现的最短路径。

本项目最终目标仍是在等价语义、正确性及持久化保证下，显著超越 Kevy Embedded、Redis 和 Valkey。此次 Q 的字典与单线程完整 Store API 实验不构成最终达标声明。原创性、数学复杂性和理论统一均不作为评价指标。

## 2. 恢复与完成范围

- 恢复 Q6 R3：`dcd79a70eea2dbd3939fddb242e87d7d79342efc`；Q6 已完成的 C1/C2 不重跑。
- F 继承点：`564a15be867ba8c7c8d2f621bf1d637641317dce`。保留其完整引擎反向结果与硬件门。
- 本轮测量源：本地 `d8d6a885664d5447c167e8bba61d02aa0d710bfa`；公开等价源 [`1d5ba7a773ef1c4c690d31e2d2380175165bccb1`](https://github.com/nazozero/nazo-state/commit/1d5ba7a773ef1c4c690d31e2d2380175165bccb1)。二者完整 Git tree 相同：`6aeb2e3571dfea22f5c47644bb9f7c50caebcc9b`。
- Rust **1.100.0 / Edition 2024**；hashbrown **0.17.2**；foldhash **0.2.0**。实际 host 报告 Intel Xeon Platinum 8573C、64B cache-line 粒度。共享 guest 不等于物理独占。
- C1：29 个预先声明的任务，403 个串行平衡进程，6,316 条记录，1,264 个汇总单元。其中包含32,505,856个逐操作/时钟对照样本的精确整数直方图。
- C2：31 个独立计数进程，311 条记录；真实非 Clone 对象、完整碰撞、增长/缩容、所有权提取和销毁均核对。
- 全部实验完成，没有运行或排队中的 benchmark。403个进程的全部806个 stdout/stderr成员、31个计数进程的62个成员均保留；未丢弃慢轮或异常长尾。

来源：[原始与汇总](results/)、[C1独立复算](review/C1_INDEPENDENT_AUDIT.json)、[C2非作者复算](review/C2_ROOT_AUDIT.json)、[实际机器码审查](review/CONTROL_BINARY_REVIEW.md)、[精确来源映射](SOURCE_MAPPING.json)。

## 3. 上一轮比较中必须拆开的成本

Q6 的 `HashMap<K,V>` 与 cached `HashTable<Record>` 同时改变了 API、记录布局、完整 hash 过滤和 rehash 回调。原结论只支持整体实现取舍。本轮用以下控制分离它们：

| 对照 | 实际变化 |
|---|---|
| filtered / recompute | 相同 HashTable、记录布局、完整 hash 谓词、Entry；只切换扩缩容回调读取 hash 或重新哈希 Key |
| cached / filtered | 相同布局、resident hash、扩缩容；只切换候选的完整 hash 预过滤 |
| direct / lean / cached | 成熟实现与更小记录的净取舍，不能假装只测“8B字段” |
| cached / lazy | 相同记录与 hash；Entry 先预留，或找到缺失且确实 Put 时才插入 |
| baseline / filter | 六个既有查找谓词加 `e.hash == query_hash`；无额外字段、锁、队列、生命周期或事务机制 |

实际 ELF 检查确认：在复核的 Fold / Bytes<256,true> / Owned 实例中，filtered/recompute 的计时查询函数被编译器合并为同一个机器码函数，两边插入都真实写入 hash 字段；重建时确实分别读取 resident hash 或访问完整 resident Key。差异没有被编译器消除，也没有靠额外 black_box 人工制造。

在本机目标下 SwissTable 仍扫描16个 control bytes。EVEX mask 指令的出现不等于一次扫描64字节，更不能由 wall-time 推断 cache-miss、RFO或一致性流量。

### 完整访问路径的成本归属

普通读取依次需要从query计算hash、选择并进入shard、扫描control group、取得候选Record、验证完整Key，再借用Value。对Vec-backed Key，Record中的指针/长度到Key内容之间存在地址依赖；Box值还在Record到payload之间增加一次指针依赖。多条独立查询可能重叠，编译器与CPU也会调度或推测执行，因此这些阶段不能简单相加为一次查询的实测延迟。

| 工作 | 本轮可以确认的消除 | 仍然必须支付或计入的成本 |
|---|---|---|
| query hash | 正确绑定的PreparedRead可复用同一query的hash | 普通新查询仍读取并哈希Key；resident hash不能先于定位被取得 |
| control筛选 | 成熟SwissTable用16B SIMD匹配一次筛出多个候选 | 后续probe、真实命中和完整碰撞仍需处理；16B加载可跨64B cache line，不能等同于一次物理miss |
| Key Eq | 已有完整hash字段可拒绝部分tag假候选 | 先读取candidate Record中的hash，真正命中仍需完整Eq；不能据逻辑Eq次数推断总线流量 |
| native Value | inline owner删除额外owner指针与单独节点分配；借用避免Clone | Value自身拥有的堆分配仍真实存在；大inline数组在重建时仍须移动 |
| 动态维护 | absent-only插入可避免命中替换时不必要的预留 | 新键、墓碑、删除后保留及再次增长必须按整条轨迹计费 |

同一64B cache line能容纳多少Record由实际stride、对齐和占用决定，不能把“多8B字段”直接换成固定的miss次数。Table申请字节、逻辑Hash/Eq/分配计数、进程RSS/PSS、CPU时间分别回答不同问题。详细依赖与成本模型见[独立成本审查](review/PRIOR_AND_COST_AUDIT.md)，机器码证据见[ELF审查](review/CONTROL_BINARY_REVIEW.md)。

## 4. Resident hash 缓存：真实省计算，但不是免费

独立生命周期计数中，同布局缓存/重算总 Hash 调用为 **45,056 / 71,164**，删除了 **26,108 次 resident Key 重算**。64B Key 少向 Hasher 提交1,879,776B，256B Key少6,892,512B；这是逻辑接口输入量，不能改称实际内存总线流量。

两边每阶段 Eq、容量、申请字节、分配次数与 Value 创建/析构完全相同。普通 hit和miss仍各自对4,096个查询执行4,096次 Hash。**保存 resident hash 无法自动消除新查询的 hash。**

下表是65,536条记录、foldhash、拥有64B堆 payload的非Clone值，从空表自然构建的完整成本：包含 Key/Value创建及全部自然扩容；allocator已由前面阶段预热。单位ns/插入。

| Key | 同布局重算中位数 | 同布局缓存中位数 | 缓存/重算，同轮比率中位数 | 缓存更快轮数 |
|---|---:|---:|---:|---:|
''' + '\n'.join(cache) + '''

这些数值说明长Key重建存在可删除的真实工作，但不能用它们宣布新增8B字段在所有场景都值得。真正lean记录仍是必要强对照：131,072个物理bucket时，增加8B记录字段占用额外1MiB table申请空间；50%装载率相当于每个live记录额外16B，约85%时约9.41B。空桶也为记录步幅付费。

短u64的强对照保留反向结果：direct在65,536条时hit/miss/churn分别15.578/4.591/58.743ns，cached为15.864/4.755/66.519ns；表申请空间5.125/6.125MiB。这是净表示取舍，不是锁、TTL或generic Baseline可直接删除hash字段的证据。

完整reserve/shrink及全部键长、seed、轮次和范围保存在汇总中。某些同轮reserve反向或波动很大；仅因两边各自中位数差距大，不能宣称每一轮都赢。本轮不制定“超过某固定键长就必须缓存”的通用阈值。

## 5. 利用现成hash过滤Eq：局部收益未通过默认采用门

这项候选不增加元数据。4,096次64B负查询中，完整Key Eq从250次降到0；4,096次命中从4,116降到4,096，只减少20次假候选，真正命中仍需完整Key比较。完整hash碰撞时，三个控制都执行8,128次构建Eq、8,256次命中Eq、16,384次负查询Eq，保持精确身份。

以下是完整 Baseline API 对照：同hash/seed、256shards、真实原生所有权、条件时钟、锁、FnOnce更新与双键事务。CPU单位ns/逻辑操作，churn若出现则是一对remove+insert。比率低于1代表候选更省CPU；最后一列按同轮配对，而不是按两边中位数猜胜率。

| 场景 | Baseline CPU中位数 | 六谓词候选CPU中位数 | 候选/基线，同轮比率中位数 | 候选更快轮数 |
|---|---:|---:|---:|---:|
''' + '\n'.join(complete) + '''

对应256B负查询的wall中位数166.136→150.114ns；同轮wall比率中位数0.9323，6/6轮更快。1024B负查询同轮比率0.9151，也为6/6。这是有范围的实测优势；并未转化为全路径支配。

短u64、50%读/50%更新的独立逐操作样本如下。各单元是4轮各自分位数的中位数，不是把所有轮次混合为一个服务分位数；时钟成本未扣除。

| 模式 | P95 ns | P99 ns | P99.9 ns | 各轮P99.9范围ns |
|---|---:|---:|---:|---:|
''' + '\n'.join(tails) + '''

四轮P99.9逐一为基线286/291/293/313，候选307/308/298/374；四轮均较差，同轮比率中位数约1.0659。长键尾延迟也有明显反向及共享环境异常，全部直方图和max保留，不能只挑负查询的平均成本。

还有一项统计陷阱被复核发现：Sip/64B mixed50用两个中位数相除会得到约30.7%改善，但只赢1/6配对轮，同轮比率中位数1.0278。此类数字不作为采纳依据。完整paired记录见[PAIRED_ENGINE.json](review/PAIRED_ENGINE.json)。共享guest的配对胜率也不是统计显著性或物理独占证明。

**决定：六谓词patch保留为可复核研究候选，不作为默认生产修改，也不为它新增自动选择策略或运行模式。** Baseline与候选的全部分配、请求内存、创建和析构计数逐阶段相同；它没有带来内存收益。

## 6. 已经值得保留的工作消除：惰性结构变化

hashbrown0.17.2的HashMap插入与HashTable::entry都会在查找前预留增长空间。填满逻辑capacity56后，替换已存在的Key：Direct/Lean/Cached的capacity56→112；Lazy保持56。Direct/Lean/Recompute需57次Hash（一次查询加56条resident），Cached/Lazy只需一次。

Baseline先find_bucket_index，只有缺失且Change::Put才insert_unique。因此Keep、Delete、已有值替换、callback panic、before_publish失败不会仅因一次Entry调用而提前扩容。不要把“两个API调用”直接理解为可删除的重复工作。

114,688个u64键、同cached布局的完整路径显示延迟做事的收益和代价：

| 模式 | 已有键替换ns/次 | 替换后table MiB | 后续新键churn ns/对 |
|---|---:|---:|---:|
''' + '\n'.join(lazy) + '''

Lazy在替换阶段保留6.125MiB，避免预先扩大一倍；但后续真正的新键churn仍可能触发维护，不能把工作延后说成全部消失。本轮不强行把所有成熟表改成双探测；F直接保留Baseline已有的正确惰性路径即可。

## 7. 原生Value与容量演化：Inline默认，不强加无装箱定律

普通非Clone对象可在独占结构更新期间移动，借用期间不能移动；这不自动要求永久稳定地址。普通Vec/String等原生所有权可直接放入Record，rehash移动其owner header不复制payload内容。

大Value则有真实取舍。独立census中，16,384个u64键、256B值，Direct inline的live/全过程peak申请为8,683,536/13,025,312B，Box为4,751,376/4,751,376B；但全过程（含最终shrink）allocation次数从15增至16,399；在16,384条live的增长快照处则分别为14/16,398。删除到512条后，inline仍保留8,683,536B，Box为688,144B，直到显式shrink或销毁改变容量。

同批timing中，111,411条u64键的cached控制，256B inline新键churn为425.850ns/对，Box为139.955ns/对；forced reserve为88.954/5.629ms。该数据只支持这种大值、容量演化、访问需求下的表示取舍；不能把Box初始预留目录的3.125MiB当作包含全部payload的总内存，churn后/forced reserve后目录已分别变为6.250/12.500MiB，也不能借此规定所有V必须装箱。

输入Key、输出Vec、allocator保留页会影响RSS/PSS。完整256B引擎在构建后PSS中位数约33.42MiB，query fixtures及churn后约70.54MiB；销毁store后快照仍受fixtures/allocator保留影响。真实计数中的requested-live最终归零不等于进程RSS归零。

31条生命周期中，362,656个Value创建/析构和322,259次allocation/deallocation完全配平，无realloc。Baseline自身没有reserve/shrink公共API，计数明确标为不支持，没有伪造缩容能力。

## 8. PreparedRead的边界

现有PreparedRead缓存查询hash与shard，且绑定store和query借用；不缓存value或bucket位置。它可消除同一稳定查询后续重复Hash，容量变化也不产生旧bucket解释问题。完整Key比较、TTL和锁仍然保留。

C1测了handle vector构造、首次hash、重复读取及vector销毁的总成本；以65,536键、262,144次读取的batch为例，是随后4遍读取。长Key观测优于普通逐次hash，u64反向。但是这两个phase在同进程中顺序固定、之前经历不同cache/allocator状态，**不将其差值作为随机对照的因果加速倍数**。直接保留既有API，只在调用方确实重复读取相同稳定query时复用，不新增一层全局query缓存。

## 9. 给F的最小存储方案

采用现成的 `HashTable<Record<K,V>>`。Record只保留必要的完整Key、原生Value、用于重建的cached hash及需要的deadline。只在受影响shard内保持合法借用；常规查询hash一次，借用读取不克隆Value；精确碰撞仍执行Eq；非TTL命中和负查询不读时钟；仅缺失Put才执行实际插入/扩容；旧值与Key保持正确的锁外析构顺序。

这些大部分已经是当前Baseline的行为，本轮证据支持保留。没有必要为了给研究冠以新名字而加新容器、开关、unsafe索引或第三种owner。大Value是否由调用者提供Box是类型和完整资源成本的决定，不能强制一律inline或一律稳定地址。

F下一步应把注意力放在已经观察到的完整路径问题：固定live量churn的容量演化、实际大值移动/保留、稀疏TTL收益与普通操作成本之间的取舍。若尝试缩容或更小预留，必须同时计费再次增长、完整生命周期、CPU和尾延迟；不因局部减少内存就默认采用。没有明确差距时继续采用当前成熟路径。

简明交接见[HANDOFF_TO_F.md](HANDOFF_TO_F.md)。该方案不宣称达到通用数学下界，更未宣称已经超越Kevy/Redis/Valkey。

## 10. 验证、适用范围与恢复

语义gates包括140,000次七控制差分操作、完整hash碰撞、非Clone值与精确Drop、借用String/str、panic不发布、TTL和双键事务；17项Baseline-filter测试中14项直接复用原始Store测试。实际ELF确认关键机器码；独立oracle复算全部样本/汇总，root另外复算C2，作者身份均披露。

本机仅提供共享guest观测。CPU字段是进程CPU成本，不是多核固定吞吐下的占用率。P95/P99/P99.9是单线程closed-loop API加计时开销，不是队列服务或同步持久化尾延迟。没有PMU、实际物理独占或多核竞争证据；[#35](https://github.com/nazozero/nazo-state/issues/35)门未通过。Root持久化源码未修改，实验wrapper未实例化durable提交链，不能把本轮普通内存Store测试冒充持久化验收。

原始聚合/直方图只作无损压缩，summary/observations仅移除JSON空白，所有值、顺序、反向轮和原始流哈希保持。没有提交ELF、编译缓存或32,505,856条有序逐操作巨型轨迹。最终artifact清单见FINAL_INTEGRITY.json。

公开源与本地测量源因提交作者/时间元数据及提交消息末尾换行差异而有不同commit SHA；完整tree一致，原始来源不被重写。可用 `git hash-object -t commit -w research/minimum-storage-round7/measurement/LOCAL_SOURCE_COMMIT.txt` 恢复精确原始Git对象，再创建新worktree运行原计划。必须使用新campaign名，不能覆盖已完成证据。详见[RESUME.md](RESUME.md)。

## 11. 原始技术依据

- [hashbrown0.17.2 HashTable API](https://docs.rs/hashbrown/0.17.2/hashbrown/struct.HashTable.html)；实际registry源hash与关键位置记录在PRIOR_AND_COST_AUDIT.md。
- [Rust Hash/Eq合同](https://doc.rust-lang.org/std/hash/trait.Hash.html)：相等键必须具有相等hash；hash相同不代表Key相等。
- [foldhash0.2.0](https://docs.rs/foldhash/0.2.0/foldhash/)；本轮固定seed仅用于可复算对照，不修改生产哈希信任模型。
- [Q6固定报告](https://github.com/nazozero/nazo-state/blob/dcd79a70eea2dbd3939fddb242e87d7d79342efc/research/observation-round6/REPORT.zh_CN.md)与[F固定报告](https://github.com/nazozero/nazo-state/blob/564a15be867ba8c7c8d2f621bf1d637641317dce/research/issue42-paid-location/REPORT.zh_CN.md)。
'''
    (ROOT / "REPORT.zh_CN.md").write_text(report)
    print(f"wrote REPORT.zh_CN.md ({len(report)} characters)")


if __name__ == "__main__":
    main()
