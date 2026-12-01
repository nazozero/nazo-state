# 四个闭环写入者的单 WAL 批次上界

固定源码为 `af3f425c13d345e168eddb91dec60ee53baee237`。假设单实例、四个调用者、健康的连续单键更换写，每次请求产生一个 WAL frame，每人至多一笔未返回请求。一个成功批次用一次同步，每一帧只覆盖一次。只计请求窗口内完整批次。结论针对这条路径的取批策略。

## 相邻两批最多重用一个调用者

令 Aᵢ 为第 i 个同步批次覆盖的调用者集合，bᵢ 为其大小。交集满足 max(0, bᵢ+bᵢ₊₁−4) ≤ |Aᵢ∩Aᵢ₊₁| ≤ 1。左侧来自集合容斥。右侧来自以下执行顺序。

1. 领导者在持有 state mutex 时取走唯一 journal，冻结全部 pending。随后逐帧追加，在全部帧写完后同步一次。同步系统调用成功返回的瞬间，领导者仍占有 journal。其他调用者可加入 pending。[取队](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/commit.rs#L40-L74) · [同步](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/journal.rs#L102-L117)
2. 领导者在同一把 mutex 下登记 completed 并归还 journal，释放 mutex 后才 notify_all。上一批等待者获得 mutex 后先检查 ticket，完成者直接从 append 返回。每个已完成请求还要发布内存状态、释放其分片锁并返回公开 API，自己的下一请求才可能入队。其余同批调用者的公开 API 此时可以仍未返回。[完成与唤醒](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/commit.rs#L117-L128) · [公开写](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/durable.rs#L304-L325) · [发布](https://github.com/nazozero/nazo-state/blob/af3f425c13d345e168eddb91dec60ee53baee237/src/store.rs#L369-L399)
3. 若上一批某个调用者的新请求能进入紧接着的一批，它在 journal 归还之后、下一批冻结之前入队。同一持锁段内，它随即取得可用的 journal 并冻结整个 pending。因此它必定是下一批领导者。第二个这样的调用者来不及入队。若原先 pending 的未完成等待者先拿走 journal，则下一批不含刚完成的调用者。这个顺序允许新来者抢在被唤醒者之前，并不要求所有旧请求已从用户 API 返回。

于是每对连续批大小之和至多 5。对 m 个完整批次、N = Σbᵢ，有 2N−b₁−bₘ ≤ 5(m−1)，长期平均批大小 B 至多 2.5。所有相邻对的重入总数至少为 max(0, 2N−b₁−bₘ−4(m−1))。若报告第 2 至 m 批中重入者所占份额，分母为 N−b₁。长窗下下界趋于 max(0, 2−4/B)。每对的容斥式或带边缘项的有限窗口式均可独立验证。

## 同步窗口与外推

在同一成功窗口中，S 为真实同步数，B=N/S，L 为每次同步的平均墙钟秒数，O 为所有这些同步墙钟秒数的和除以窗口时长。X=O×B/L。现有单 journal 同时最多一次同步，O≤1。固定 B 与 L，消掉所有非同步间隙的理想提升至多为 1/O。固定 L、以目标速率 X★ 追平，若能占满同步窗口则至少需要平均批大小 X★L；任何正的空隙都只会提高这个需求。跨排名/探针窗口代数代入仅供灵敏度估算。改变批大小可能同时改变 L。仅凭并行的同步系统调用时长无法得知物理设备发出了几次 flush。

## 复核与适用条件

运行 `python3 closed_loop.py`，对比 `result.txt`。程序枚举调用者身份、在途同步和刚成功返回但尚未归还 journal 两阶段、pending、已登记完成而尚未返回 API 的集合。它允许旧调用者在归还后尽早返回、晚返回、正在同步时的新调用者入队，以及归还后新来者与原 pending 等待者任意抢先。为检验上界，程序放宽实际分片冲突、锁公平性和调度延时。每个输出的相邻组合只表示抽象模型可达。它不预测各组合出现的概率或目标机性能。

若实测同一前提下相邻两批交集超过 1，便足以推翻模型或日志归属。须保留两批完整调用者身份与取队、完成、API 返回时刻后对照源码。多实例混算、后台提交者、同一调用者流水线多笔、单请求多帧、checkpoint、重试或失败退出、重叠同步、归还 journal 后人为攒批，都会改变计数或时序，须重新推导。P2、A2、S3/S4 有各自的执行顺序。
