# #120 两台容器合并验收

对照 main 8c3179143f9427d931bff7b1e2d4f64a2d283e23。嵌入式两臂使用同一驱动 ELF，主线臂是原泛型 Store<[u8;16],Vec<u8>>，候选臂是 ByteStore。TCP 的主线臂运行实际生产 ELF。每轮校验回复、状态和操作数。吞吐为完整驱动窗口，包含生成、调用、结果消费和释放。实例并非线上客户，无法从这里估计工作负载的生产占比。

## 复现

工具链 Rust 1.100.0，release 与锁定依赖。现有驱动、固定 CPU 分组、配置和基本命令见 [前轮复现说明](https://github.com/nazozero/nazo-state/blob/2f18cd2bf15ba1c562d35edacece8c5d9ef7c328/research/byte-ops-273/REPRODUCE.md)。每个容器独立目录，共用同一次 release 构建的服务及 native driver。文件名 abi 是同一驱动。每块 raw 中的 elf.sha 和 env.txt 记录实测身份。数据中 P99.9 空格表示采样门未到。

1. 为每个已固定 SHA 检出独立源码，并按上述复现说明构建服务及 iface。仓库依赖锁与测试驱动依赖锁分别固定。
2. 在两个容器各放入 abi、base-server、new-server、meter、paced、hot、面板脚本和父目录的 panel-run.sh，执行 python3 ../panel-blocks.py gb1 或 bfk。沿用原实验 CPU 掩码及公网部署之外的本机回环路径。
3. 解包时保留 host、block、round 和 seed，再在留存的 raw 上执行 python3 stats.py fifth（其他阶段替换目录名）。python3 result.py fifth 生成简表。pairs.csv.gz 含两臂每轮的绝对数据，absolute.csv 中的绝对中位和逐对比值中位是两种不同统计。
4. thresholds.py 单独运行命令用于归因。它不复现整组命令的顺序和驻留状态，不能替代面板。distribution.py 回放同一随机流和热点计数。wide-deadlines.rs 只依赖本地 nazo-state，通过 Cargo 独立引用当前源码后可运行。

## 工程变化和反例

b87b0b2 的首次四块完整面板仍有七格未通过，详见 fifth/TABLES.md。包括四调用者热点 INCR 全部 24 轮落后。小行相同桶大小下多容纳两个字节的设计，以及此后的源码阶段均独立保留。第九版将宽值的长度和可选期限索引放进桶内，桶本身增加 8 B。需要分别实测总驻留和完整操作时间。修改同一提交中的多个步骤，只能直接把对照收益归到组合。

旧阶段 e0d6a67 的完整 Linux 测试在已有的 shard-persistence restore 测试中出现一次意外错误类别。保留失败日志和单独控制。该 crate 相对于基线无变更。旧主线报告也记载过该目录锁的 WouldBlock，不能据此确定本次断言的实际 errno。随后版本均以自身测试结果判断。
