# Checkpoint · 第二阶段前三步

生产身份保持 `1be418ac11b1df90e8291968b74f0a56ea16e70f`，未改引擎/服务/API/锁文件/默认行为/持久化格式。本分支仅固定当前性能证据及成本账本，不是性能优化候选。

已完成：当前原生、TCP、Memory/Write/Sync、运行时默认配置及可靠性差异面板（Kevy 固定 core,persist 构建，未测全默认 Cargo features）；绝对值和逐轮配对；开放队列分段；same-ELF 长短工作量；原生 Record 析构位置干预、分配计数、glibc free 栈、同步次数；源文件及实际 ELF 身份核对。

当前首要短板：8K 四调用者安全普通读取、主线程构造对象的并发 take/Drop、Sync 并行写与单 reactor 逐命令同步，以及 Write 每事务两次 write 的固定成本。仅前三项具有完整 API 的不利结果；Write gather-write 是待实现/待独立验收的最小候选，不预先承诺收益。

已确认：Record 存在 glibc free 内部锁竞争；改变构造线程组可反转同 ELF 结果；Nazo TCP Sync 每 SET 一次同步而竞品自然合批；WAL header/payload 两次 write。未确认：读取差距中 hash/锁/缓存/布局的贡献比例、开放负载首次服务暂停的内部成因。

不重启任何持久化架构专项；不采用延迟析构、换默认分配器、弱哈希或旧 I/O 隔离候选。#92 历史不利结果和 G3/掉电/时钟/跨实例/长期资源及完整替代限制全部保留。下一步先与“当前研究方向”核对上述少量问题，再决定是否授权最小工程验证。

完整交付索引：[报告](REPORT.md)、[闭环表](TABLES.md)、[开放表](OPEN.md)、[源码账本](SOURCE-AUDIT.md)、[复现](REPRODUCE.md)、[身份](identity/)、[逐轮证据](evidence/)。最终研究 Commit 与其 CI 链接记录于 #93 评论，避免自引用 SHA。
