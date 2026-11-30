# prepare_read 完整成本审查与 S 交付状态

本次只读审查固定候选 `af3f425c13d345e168eddb91dec60ee53baee237`。没有生产修改，没有执行新的性能实验。新增的独立 lifecycle harness 已写入 `research/read-convergence-after64/prepared/`，仅由主控后续统一编译、验证和计时。

## 1. 可复用的究竟是什么

固定源码 `src/store.rs:132–159, 233–255` 表明 PreparedRead 仅保存分片 RwLock 引用、查询引用和已计算的 64-bit hash。普通 `Store::read` 直接执行 `prepare_read(key).read(callback)`；普通读取每次只哈希一次、路由一次、查表一次。源码中没有可从普通读取中再删除的重复 Hash 或重复查找。

PreparedRead 每次调用仍取得该分片读锁、执行 HashTable::find、用完整 Eq 判定查询与 resident key 相等、检查当前 TTL，再在锁内借用值。它不缓存 entry 指针、桶位置、值或“上次命中”结果。因而其安全收益边界是跨请求复用已付过的哈希及分片选择，不能删除生命周期协调、重新查找或完整相等性判断。把它称为直接定位缓存会误导。

来源：<https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs>

## 2. 生命周期和应用边界

句柄同时借用 Store 与 query，不能用到另一家 Store，也不能超过任一被借用对象的寿命。query 的 Hash/Eq 身份必须在句柄整个驻留期保持稳定，包括内部可变性；`Copy`/`Clone` 只复制这组借用和整数，不会克隆 key/value，不会增加 entry 引用计数，也不会长期持锁。

值替换、删除后同键重插、表扩容、显式 shrink 不使其桶指针失效，因为句柄根本没有桶指针。每次重新 probe 才能保持这种性质。TTL 仍在每次访问时判断。回调在读锁内运行且不得重入来源 Store。固定源码已有 prepared handle 在 shrink 后继续正确读取的测试；这是语义证据，不是新的性能结果。

适合模型：业务原本就持有稳定身份，例如一个长期对象/连接已经保存查询 key，后续请求通过该对象取得已建句柄。应把句柄置于已有生命周期里，计算它活到何时、复用多少次及附加驻留内存。

不应外推：每次收到任意字符串请求后，先在另一张 map 中查询该字符串来找到 PreparedRead。这个步骤又引入哈希、查表、同步及缓存生命周期；若真实程序需要它，必须一起测量。不能预先为所有可能输入建句柄，也不能凭预计算路径宣称默认安全读取反例消失。

## 3. 24 B 不是所有 Q 的通用大小

CNB #64 的 `type Handle = PreparedRead<Key, Vec<u8>, Key>` 使用 sized `Key`，实际为 24 B。固定实现中：

| 查询类型 | 64-bit 目标上的结构构成 | 应报告的句柄大小 |
|---|---|---:|
| `Q = [u8; 16]` / `Vec<u8>` / `String` | shard 瘦引用 + query 瘦引用 + u64 | 通常 24 B，以 size_of 为准 |
| `Q = [u8]` / `str` | shard 瘦引用 + query 胖引用 + u64 | 通常 32 B，以 size_of 为准 |

65,536 个 24 B 句柄仅槽位为 1,572,864 B = 1.5 MiB；32 B 则为 2,097,152 B = 2 MiB，另有 Vec 容器头、分配器布局及查询 backing storage。若 query 本来已驻留，不能重复收费；若为了准备引入新的复制或保留，则必须计入。drop 句柄本身没有 owned payload 析构，但句柄 Vec 需要释放；分配器可能保留页，不能把 drop 后 RSS 不降解释为 live handles 仍存活。

## 4. #64 已有证据支持什么

公开 methods 中 `diagnostics/read.rs` 的方法是同进程保留 Nazo 和 Kevy、先准备全部句柄并逐键核验，再执行随机索引循环。每轮查询 65,536 个稳定 16 B array key，单次循环 4,194,304 次读取，平均 64 次/键；ordinary/prepared/hashonly/Kevy 正逆序配平。原始表有五轮。

独立算术复核（不是新实验）：每轮两个同模式循环的 CPU 平均后，prepared/ordinary 为 0.55314、0.48499、0.46579、0.43411、0.45409。构建 17.17–18.18 wall ns/键，按每循环 64 次/键摊销约 0.268–0.284 wall ns/读。句柄槽位驻留 1.5 MiB。这支持进一步验证稳定键复用；不证明普通读应改为弱哈希，也不证明总成本等于上述 steady 结果。

局限：构建只记 wall，未单独记录其 CPU；drop 未计；两引擎同时驻留；预建查询与句柄布局改变缓存访问；没有长短 key、Miss、少次复用及完整应用生命周期对照。因此不能用 ordinary 减 prepared 的差值冒充“哈希花费若干纳秒”，也不能将两个阶段相加声称获得实际端到端测量。

算术结果保存在 `legacy-prepared-arithmetic.json`。来源为已经校验公开结果包内 `read_ablation.csv` 和方法包 `diagnostics/read.rs`；包公开入口：<https://github.com/nazozero/nazo-state/issues/64#issuecomment-7288023003>、<https://github.com/nazozero/nazo-state/issues/64#issuecomment-7275085170>。

## 5. 最小可证伪实验

新增 harness 的四模式为 ordinary_vec / ordinary_slice / prepared_vec / prepared_slice。首先比较同类型查询，跨类型比值另行标明。所有模式使用同一 resident Store、相同默认 RandomState、同一 query 数组、同一预生成洗牌 trace、相同每字节 payload 消费及计时前后完整 oracle。

主 total pass 计入句柄分配、构建、真实循环与销毁；只在多生命周期 block 外取时，不逐请求计时。每个 cycle 都重建和销毁句柄，确保通过增加 cycle 放大样本时没有偷增 reuse。四模式正序加反序，多 block 轮换起点。阶段拆分放在独立 components pass，不能替代主要总成本判定。内存快照另做，保留 RSS/PSS 端点和容量字节，不与计时混合。

有限维度：key 长度 16/64/256 B、工作集 256/65,536、分片 64/256/1024、reuse 1/2/4/8/32/128、hit rate 0/50/100%。不必机械运行全笛卡尔积；主控按预注册分层先覆盖 16 B/256 shards 的 reuse 断点和两工作集，再在已观察到边界附近扩展键长、Miss、分片。单线程实验仅证明模型的单线程收益，多线程/shared-key场景不可凭此宣称相同比例收益。

令 N 个稳定身份复用 r 次：

`T_ordinary = N × r × t_ordinary`

`T_prepared = T_allocate + N × t_build + N × r × t_prepared + T_drop`

若 `d = t_ordinary - t_prepared > 0`，理论摊销门槛为 `r > (T_allocate + N × t_build + T_drop)/(N × d)`。只能作为测量解释；驻留造成的 cache/内存差异已经会改变 d，不能把 d 当跨键长/工作集的常数。正式采用看实际测得 lifecycle total、CPU、内存和真实应用尾延迟，而非该式算出的某个“通用两次即回本”口号。

## 6. S 最新可用交付

本次读取 #49 的公开状态：共 10 条评论，最新更新 `2026-11-30T01:44:31Z`，最后一条为 U9 交接。S 最新固定交付仍为 `3c2654717879c3f3565288e85cf4969f7d517790`，PR #60 为 open/draft/未合并，明确“不晋级”。PR #55 仍为 open/draft，固定 `fea801e0e62a8936300f9520768d37836c7986ab`，也明确不能当通用收益合入。最新 PR 搜索没有发现晚于 #63 的新 PR。

S9 完成 152/152 研究运行，正确性和实际 syscall 故障检查通过；但默认 single64 candidate/prior 吞吐中位 0.983427，固定映射 4KiB/4worker 吞吐 0.988679、CPU 1.006660；mixed50 P99.9 三轮变差。这些是保持基线的反证，不因 #64 找到单 WAL 同步串行化瓶颈而自动转成可用补丁。

截至本次公开读取，没有可与 #63 合并的、基于 #64 新证据通过验收的 S 候选。不能据此推断另一个会话没有进行中的未发布工作。F 保留当前持久化，实现接收边界保持开放；主控结束前再次读取 #49/新 PR 即可。

公开引用：

- <https://github.com/nazozero/nazo-state/issues/49#issuecomment-7265826814>
- <https://github.com/nazozero/nazo-state/issues/49#issuecomment-7266400362>
- <https://github.com/nazozero/nazo-state/pull/60>
- <https://github.com/nazozero/nazo-state/pull/55>

未来 S 交付的最低接收材料为：固定源与最小 diff；目标设备上串并行同步收益及 Nazo 实际 batch/在途同步收据；跨分片事务单元、ACK 前 durable、可恢复顺序、错误 fail-stop、checkpoint/目录同步不变量；故障与 ACK-crash 反例控制；单/多线程、64 B/4 KiB、混合事务下吞吐、CPU、RSS/PSS、尾部的同源重复结果。独立 S 性能不能直接转成 F 组合性能，也不得覆盖此次冻结 Store/TTL/写入代码。
