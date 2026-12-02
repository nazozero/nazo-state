# 完整原生引擎工程记录

[最终工程采用决定、跨环境对照与剩余差距](DECISION.md)

第一阶段的引擎输入为 726dd6b3。完整组合的生产源码为 63c27c6d，保持现有服务、格式和单库 Sync。默认随机密钥哈希保持原样。对照使用 crates.io 发布的 kevy-embedded 7.0.0，开启 core,persist 并关闭默认 features。发布包 SHA-256 为 577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4，包内版本源 e756b61f68c90f889757914eed4ebe608e1ea0dd。两者默认散列的抗选择键保证有别。[官方发行源](https://docs.rs/crate/kevy-embedded/7.0.0/source/) · [Kevy 哈希](https://docs.rs/kevy-hash/7.0.0/src/kevy_hash/lib.rs.html)

## 组合相对 Kevy 的实测

每格为六轮配对比的中位数。吞吐越大越好，其他六项越小越好。396 个独立进程，每轮三个引擎臂采用六种顺序，吞吐臂固定 1,048,576 次，独立计时臂固定 524,288 次。RSS、PSS 为含压测数据的整进程采样峰值。延迟为闭环原生调用夹具。无 TCP。全部进程通过工作量、结果和错误检查。绝对数、每轮范围及胜负次数见 paired.csv.gz。

| 操作／调用者／值字节／键数 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | P99.9 |
|---|---:|---:|---:|---:|---:|---:|---:|
| changing_write-1-64-8192 | 1.5413 | 0.6487 | 0.8912 | 0.8767 | 0.7179 | 0.7822 | 0.8568 |
| changing_write-4-4096-65536 | 1.0842 | 0.9024 | 0.9975 | 0.9975 | 0.9223 | 0.9781 | 0.8967 |
| churn-4-64-8192 | 2.3157 | 0.4378 | 0.8486 | 0.8343 | 0.4842 | 0.4956 | 0.1792 |
| miss-4-64-65536 | 1.2309 | 0.8265 | 0.9778 | 0.9765 | 0.8183 | 0.8165 | 0.7786 |
| mixed20-4-64-65536 | 0.9203 | 1.0958 | 0.9771 | 0.9766 | 0.8730 | 0.9736 | 0.9258 |
| mixed50-4-64-8192 | 1.0805 | 0.9308 | 0.9188 | 0.9119 | 0.6834 | 0.6791 | 0.6991 |
| read-1-64-8192 | 1.0775 | 0.9282 | 0.9062 | 0.8929 | 0.9497 | 0.9389 | 0.9907 |
| read-4-4096-8192 | 0.8639 | 1.1604 | 0.9856 | 0.9852 | 0.7945 | 0.7983 | 0.8885 |
| read-4-64-65536 | 0.7965 | 1.2552 | 0.9774 | 0.9770 | 0.9736 | 1.0508 | 1.0082 |
| ttl_read-4-64-8192 | 0.9724 | 1.0275 | 0.9080 | 0.9005 | 1.0253 | 1.0696 | 1.0539 |
| tx2-4-64-8192 | 140.4900 | 0.0218 | 0.8816 | 0.8681 | 0.0036 | 0.0034 | 0.0027 |

mixed20 表示 80% 读，churn 包括成功 GETDEL 和带 TTL 的重新插入。tx2 在 256 分片中 Nazo 锁定涉及的分片，Kevy 使用官方公开的 atomic_all_shards。该数字高度依赖事务 API 的锁定范围。相对 726dd6b3 的全部单元也在 paired.csv.gz，其中四调用者 4 KiB 覆盖吞吐为 0.9455，CPU/op 为 1.0467，P99.9 为 0.9056。该负载的计时窗口没有 sweep 调用。

## 保留及淘汰依据

- 63a97ef 单独消除宽事务的二次路由查找。64 键删除吞吐 1.089 倍。2e725f9 引入已验证的小事务所有权处理，双键覆盖 1.536 倍，64 键删除却降至 0.904 倍。两项结果均相对相同生产父提交。
- 22eaa49 对 3 至 64 键以定长索引定位首次出现的输入，哈希相等时仍检验完整键。每个操作只按有序的分片列表取锁一次。2 键覆盖/删除吞吐分别为 1.515/1.145 倍，64 键为 1.533/1.465 倍。对应 CPU/op 为 0.656/0.874、0.649/0.669 倍。64 键删除的动态路径相对同一 ELF 的静态路径吞吐 1.786 倍，双键删除只有 0.917 倍，P99.9 为 1.151 倍。双键覆盖相对 #85 候选只有 0.941 倍。碰撞、析构、panic、恢复和逐字节 WAL 证据见 qa/。
- 63c27c6d 在扫除已到期对象时只将键和值移出锁供析构。受控满批临时分配 33,538,048 → 20,961,280 字节。该机制保留同一时机的析构。观察到单轮并发读 P99.9 最坏 1.326 倍，详见 ../record-layout/。
- 普通单键写使用 OccupiedEntry 的消融源见 guard-entry.patch.gz。修正后的四调用者 4 KiB 写吞吐 0.998 倍、CPU/op 1.030 倍。保留参照实现。guard/ 保存了最初观察窗口 1 秒时长下限影响短固定工作量的无效吞吐试验。guard-corrected/ 和 combination/ 用 1 毫秒下限，并逐进程断言实际分母等于最长工作线程或维护耗时。历史 #82、#80 面板最短实际分母分别为 1.00524、1.01527 秒。
- 相同 ELF 单独将 64 字节 stride 的表首地址对齐至 64 字节。65,536 键四调用者吞吐中位 1.018 倍、CPU/op 0.993 倍，P99.9 为 0.894 倍；8,192 键 P99.9 为 1.018 倍。保留默认分配器。缺少硬件计数器证据。
- 普通读取的安全哈希、桶探测、TTL 取时钟及热集研究见 ../native-read-path/，大工作集、分配器及 TTL 负载边界见 ../record-layout/。吞吐、内存与三个尾部尚有确定反例。

## 复跑

Linux x86-64、Rust 1.100.0。环境和实际 ELF 摘要在 environment.txt、observer-sha256.txt 以及每组 plan.json.gz。挂载为 WSL2 虚拟磁盘上的 overlay，CPU 配额 max 100000，物理独占未确认。每个 plan 可解压查看全部真实命令和顺序；每个 rounds 文件均为小型聚合行，没有原始时序或二进制。

1. 准备同一仓库的干净 git archive 到 /eng/base、/eng/final1、/eng/route、/eng/combined、/eng/indexed，分别使用 726dd6b3、63c27c6d、63a97ef、2e725f9、22eaa49。/eng/f85 使用 cded3323。所有目录使用各自依赖锁。
2. 对每个完整引擎输入，从本分支 gzip -dc 解出 observer.patch.gz，在输入根目录 git apply。此补丁仅还原原 #82 验收工具的实际源字节。将 acceptance 目录复制为同级 bench，在输入根目录执行 cargo +1.100.0 build --release --locked --manifest-path bench/Cargo.toml --bin acceptance-closed。将 bench/target/release/acceptance-closed 复制至 /eng/<arm>-accept。配置来自原 Cargo.toml 的 thin LTO、单 codegen unit、debug=2。源码与锁可用 observer-sha256.txt 对照。
3. 原 #85 驱动从 720036c5 的 docs/convergence/21102/evidence/memory/ 取得。运行以下命令时为输出选择新目录。

~~~sh
M=/eng/tools/docs/convergence/21102/evidence/memory
python3 build_route.py "$M/native.rs" /eng base route combined indexed f85
python3 route_panel.py "$M" /eng /tmp/new-index --worker 10 --watcher 14 --candidate indexed
python3 cross_gate.py "$M" /eng /tmp/new-cross indexed
python3 native_panel.py /eng /tmp/new-memory --arm final1 --mode complete
python3 reduce.py > paired.csv
~~~

reduce.py 重算本目录收据。详细中间臂、观察方式、逐轮结果和各自实际 ELF 均在同名目录。guard 的未修正结果不进入汇总。
