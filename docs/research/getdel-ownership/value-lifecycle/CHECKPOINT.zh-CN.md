# #42 · 原生 Value 从创建到释放

**决定：保留 af3f425 的公开所有权转移，结束本轮 GETDEL 实现替换。** 在 #71/#73 的 64 B 非数字串上，两侧都交出原有的堆缓冲区。新探针追到最初分配和最后释放；已有进程记录补足了创建、预载和清理的 CPU。#73 两台机器上删除并就地析构的差额仍成立，证据不足以将其推广到整个生命周期，也不足以给具体的分配器内部操作定责。本轮没有生产补丁。

## 版本与交付

| 对象 | 核验 |
|---|---|
| [39ce24bc](https://github.com/nazozero/nazo-state/commit/39ce24bce8114057fb75c51e7607960cf0bc1398) | 有限键及正确性采用审查已固定。[CI 通过](https://github.com/nazozero/nazo-state/actions/runs/46594290906)。 |
| [8bf23dce 最终报告](https://github.com/nazozero/nazo-state/blob/8bf23dce05818414c1fd8589d76525ddf3e9a21b/docs/research/getdel-ownership/CHECKPOINT.zh-CN.md) | 研究代码、各轮数据、SHA-256 已提交。[原 CI](https://github.com/nazozero/nazo-state/actions/runs/46600947942) 在冻结清单检查停止，未运行后续测试。修复前，清单缺少本轮 64 个文件，历史条目无变动。 |
| [1ef51e1f](https://github.com/nazozero/nazo-state/commit/1ef51e1fd6ab24db0bc2b2e53294860f0702cf29) | 独立修复清单，原源码树与远端 Git tree 相符，原报告目录的 63 项 SHA-256 全部通过，冻结清单 171 项通过。[修复后的完整 CI](https://github.com/nazozero/nazo-state/actions/runs/46609443741)。 |
| [PR #72](https://github.com/nazozero/nazo-state/pull/72) | 46ddc7ba 仍为独立正确性候选，PR 开放。发布钩子返回 Err 后先解锁，再析构拒绝值和回调结果。[PR CI 通过](https://github.com/nazozero/nazo-state/actions/runs/46593060737)。 |

沿用 [#71 常用接口验收](https://github.com/nazozero/nazo-state/issues/71)、[#73 两地定向复验](https://github.com/nazozero/nazo-state/issues/73) 和 [8bf 的继承清单](../heritage.md)。双键候选、S4、P2、A2 的证据和采用边界由各自的固定点管理。

## 两条生命周期

取实际驱动的 16 B 键、64 B 非数字值、无 TTL 和四调用者，预载时生产线程复用输入字节。两引擎须使输入下一次改写后，已写入的内容依然有效。[#71 驱动](https://github.com/nazozero/nazo-state/issues/71#issuecomment-7303669906) · [#73 驱动](https://github.com/nazozero/nazo-state/issues/73#issuecomment-7304073158)

| 阶段 | Nazo-State · af3f425 | 官方 Kevy Embedded · crates.io 7.0.0，源 e756b61f |
|---|---|---|
| 值的创建与写入 | 适配器先用切片的 `to_vec()` 分配、复制一次，再将拥有所有权的 `V` 移入 `insert`。应用若已有独占的 Vec，可以直接传入。 | `set` 接受切片，在分片写锁内执行 `to_vec()`。此输入经编码选择进入堆上的 `SmallBytes`，接管同一个 Vec 的分配。 |
| 驻留 | 表内保存哈希、键、原生 V 及可选截止时间。此 V 是 Vec，三个机器字描述的 64 B 字节区在堆上。表扩容仍有独立的分配与搬移成本。 | 键、值编码、截止时间与内存计量等元数据保存在表内。目标值的 64 B 数据留在堆上，16 B 键可以内联。 |
| 取走 | 安全哈希定位分片，写锁内比较键、移出记录、判活。释放锁后移交 V，同一个值至多一个竞争者取得。 | 公开 GETDEL 取分片写锁，解析层级、判活与类型、移出条目，命中时经过写入钩子。`SmallBytes::into_vec` 在本例复用原分配。 |
| 析构与回收 | 调用者可任意持有返回的 V。本例是非空 Vec<u8>，最后的所有者负责将缓冲区归还分配器。其他原生类型可没有堆分配，也可以有应用定义的 Drop。 | 调用者获得 Vec<u8>，最后持有它的线程归还缓冲区。两侧均允许预载和最终析构发生在不同线程。归还分配器以后，页仍可能留在进程 RSS/PSS 中。 |

[Nazo 记录与判活](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L69-L85) · [Nazo 移出](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L349-L367) · [Kevy 公开写](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs#L31-L37) · [编码选择](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/string_set.rs#L33-L43) · [公开 GETDEL](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops_p2.rs#L249-L257) · [返回各编码](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/string_rmw.rs#L94-L110)

64 B 正好是这个 Kevy 版本非数字串可以从堆上原址返回的长度上界。1–23 B 内联非数字值转成返回 Vec 时须复制；24–64 B 堆上非数字值可以交出原缓冲区；超过 64 B 的 ArcBulk 在 GETDEL 时复制；规范整数单独编码并格式化返回。各长度的性能排序需各自测量。[内联界限](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-bytes/src/heap.rs#L12-L24) · [大值阈值](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-store/src/value_enum.rs#L374) · [缓冲区移交](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-bytes/src/lib.rs#L379-L392)

## 新增验证：逐个缓冲区追踪到最终释放

Rust 1.100.0，单一生产线程，四个不同的消费线程，两个引擎各三个独立进程，每进程 4,096 个值。Rust System 分配器外的线程局部探针在各阶段记录地址和请求大小。各侧 **12,288/12,288** 个值的最初 64 B 分配地址、公开借读地址、返回地址、消费线程 dealloc 地址全部相符，逐值校验内容。Nazo 的原始分配全部在应用准备 Vec 时，Kevy 的全部在公开 SET 内。每笔最终 drop 观测到一次释放。表插入期间另有分配活动，不能把公开写方法入口当作两边相同的计费起点。探针有额外借读，未用其执行时间推断性能。[探针与重现](provenance/README.zh-CN.md) · [六行结果](provenance/receipt.csv)

从原 #71 stock ELF 的 DWARF 回读，Nazo 本工况 Record 为 64 B，Kevy 的 (SmallBytes, Entry) 槽为 72 B，均不含外部 64 B 载荷、空桶和表控制区。两种槽的大小只能描述静态布局。探针中的四个消费者也都各自处理连续键区间。每进程 4,096 个首地址落在 4,096 个不同的 64 B 虚拟地址块；多个消费者的首地址落在同一 4 KiB 虚拟页的页数，Nazo 为 95–102，Kevy 为 80。这些是小规模探针的虚拟地址几何，未观测物理页、分配块头、缓存行访问、写失效或 NUMA。[原构建身份](../build-identity.json) · [Kevy 槽数组](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-map/src/map.rs#L132-L139)

## 已有记录的增量复算：从创建到析构

校验 8bf 的 reclaim.csv（120 行）和 origin.csv（60 行）后，只取四线程、即时释放、无逐笔计时的行计算 CPU。每轮的 `(setup_process_ns + process_ns) / n` 从创建引擎前连续计到全部值析构完成，包含建表、分配、填表、驱动准备、屏障及读内存用量的进程 CPU；`incl_oracle_process_ns / n` 另外包括工作线程收尾、逐键查空与引擎析构。这两个边界都是进程成本，不能相减得到某个值或分配器函数的纯成本。各格每次新建表，各轮同组先除后取中位。[计时源码](../make-reclaim.py) · [复算脚本](lifecycle_cost.py) · [绝对值、范围与轮数](lifecycle_cost.csv)

| 预载、写入与消费的线程关系 | 从删除阶段开始至清理完成 N/K | 创建至清理完成 N/K [范围] | 创建至清理 Nazo CPU 较低 | 再计终态审计与引擎拆除 N/K |
|---|---:|---:|---:|---:|
| 一个线程预载，四个其他线程消费 | 1.223 | 0.969 [0.464, 1.581] | 3/5 | 0.959 |
| 各线程预载自己稍后消费的键区间 | 0.762 | 0.727 [0.679, 0.829] | 5/5 | 0.744 |
| 各线程预载相邻线程稍后消费的键区间 | 1.069 | 0.898 [0.633, 1.552] | 4/5 | 0.904 |

这三组同时改变了值生产线程和表插入线程。另用 origin.csv 固定表插入线程，只改变 Nazo 的值来源。集中分配相对轮换分配，删除及清理窗口 CPU 比为 1.106，五轮均更高。加入创建和填表后为 1.067 [0.963, 1.231]，三轮更高。这两套记录能恢复整个创建至清理区间的 CPU，没有同边界的墙钟吞吐、逐值 P95/P99/P99.9 或峰值 RSS/PSS。原有删除阶段的吞吐、内存截点、分位数与批末持有时间继续按原边界使用。[指标与单位](../origin-audit.md)

## 归因与停止条件

- **#73 原机差额。** 四调用者当场校验和释放，Nazo/Kevy 的 CPU/op 是 1.118 和 1.250，P99.9 是 1.167 和 1.090。将释放移到窗口外后，12/12 对 CPU 方向翻转。第二台分段 P99.9 调用至返回 1.150/1.180 µs，返回后 drop 0.700/0.470 µs。两个分位数不能相加。该观测锁定了值得解释的阶段，未计入预载，不能推导生命周期全程落后或 drop 占差额的百分比。[#73](https://github.com/nazozero/nazo-state/issues/73)
- **分配器工作。** 对一个已有堆分配，即便零复制移交，最后仍要执行 dealloc。glibc 2.41 的普通堆路径可以使用释放线程的 tcache；无法进入 tcache 时，后续可能操作所属 arena 中的 fastbin 等共享结构。线程编号与每个指针实际经过哪条路径不能互相推出。固定表插入后，集中生产相对四线程轮换生产的批末清理 CPU 为 4.009×，5/5 同向，即使轮换组的每个值也跨线程释放。限制为单 arena，轮换组的批末清理 CPU 放大 6.579×。正式两引擎即时 GETDEL 的相对 CPU 干预比仅 0.965 [0.804, 1.514]，四轮两增两减。未取得 #73 原两台上的逐指针 arena、缓存事件或分配器内部分支计时。[glibc free](https://github.com/bminor/glibc/blob/74f59e9271cbb4071671e5a474e7d4f1622b186f/malloc/malloc.c#L3436-L3477) · [tcache](https://github.com/bminor/glibc/blob/74f59e9271cbb4071671e5a474e7d4f1622b186f/malloc/malloc.c#L3249-L3274) · [释放分派](https://github.com/bminor/glibc/blob/74f59e9271cbb4071671e5a474e7d4f1622b186f/malloc/malloc.c#L4686-L4699) · [正式对照](../arena/official-comparison.md)
- **采用决定。** 本例的原生移交达到载荷零复制、移交不分配的下界。当前没有可以消除的第二次值复制或第二次值释放。引擎内统一延迟析构会增加持有与清理成本，524,288 个返回槽的实测 ΔPSS 约 12.07 MiB，必须计入。保留普通读写、原生 V、锁外析构与 PR #72 的既定边界。具体分配器成本在 #73 两地的相对贡献仍开放；仅在原机或等价环境出现可复现、可干预的差额，并有完整路径指标时重新考虑生产变更。[既有完整接口对照](../interfaces-paired.csv) · [同表交替对照](../switchback.md)

## 复核

在仓库根目录运行以下命令。stock ELF 的 SHA-256 为 `980728b25af9809954fcc45d3f6627b78bf6ba4c0ef6468d7992e00e8f5bbd0b`，可从上一轮的 build.sh 重建。最后一条用本地已有 stock ELF 查看对应的两个类型。

```sh
d=docs/research/getdel-ownership
python3 "$d/value-lifecycle/lifecycle_cost.py" "$d" | diff - "$d/value-lifecycle/lifecycle_cost.csv"
(cd "$d/value-lifecycle/provenance" && sha256sum -c SHA256SUMS)
python3 tools/source_manifest.py check
readelf --debug-dump=info -W "$stock" | rg -A1 'DW_AT_name.*: (Record<\[u8; 16\], alloc::vec::Vec<u8, alloc::alloc::Global>>|\(kevy_bytes::SmallBytes, kevy_store::entry::Entry\))$'
```
