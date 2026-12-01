# 冻结候选采用清单的独立核对

核查对象为提交 ce9613752e4dcde5eaca050302e612e53300a7e2、tree fe2861e3d4b7f3bc3c40deecf1aa9a2a5d17338b。GitHub tree 和逐文件 Git blob ID 在 lineage-blobs.json，完整构建记录在 verified.json。生产源、测试源和研究证据有各自的身份。

| 来源 | 独立对照 | 结论 |
|---|---|---|
| af3f425 | 直接父提交，核心生产差异仅在 clock.rs、durable.rs、lib.rs、store.rs。journal.rs 与 commit.rs 的 Git 对象相同。 | 单 WAL、提交票据、同步完成后发布、全分片驻留 checkpoint 及目录重同步继续使用原路径。 |
| 7c0a1e82 | clock.rs、durable.rs 等对应 blob 可直接对照。格式化后对比 store.rs，完整差异是拒绝事务先释放守卫以及该行为的一个单元测试。 | 引入有界动态原子读；逐键读、prepared 读、静态事务仍各有独立入口。 |
| 46ddc7ba | 普通 before_publish 返回 Err 时 drop(locked) 在返回 TxError 之前，随后同步析构暂存对象和回调结果。源码与归档的公开 API 控制一致。 | 不承诺用户 panic 或单键失败也把任意析构移到锁外。 |
| fc14d56a、7c0a1e82 服务 | 对比 GitHub 原始 blob，再以 Rust 1.100.0 rustfmt 比对。候选 resp.rs 增加编译期的 63 个 wire key 界限检查。main.rs 移除了实验 poll 选择、可调轮转和计时探针；实际入口直接调用 reactor::serve。reactor.rs 保留 level-triggered epoll、准入/资源错误分类、逐连接待发送缓冲和命令间轮转。相对 7c0a1e82 的 engine.rs 只调整 TTL/PTTL 回复的单位舍入和有符号范围检查。 | 同连接逐命令执行，真实 fdatasync 仍可使 inline reactor 停顿。保留四项修复及后来发现的极远期限修复。 |
| C 20301、A2 及未晋级研究 | 服务 manifest 只引用 libc 和以 fixed-clock 打开的原生库。根默认 features 为空。生产入口未注册研究 executor、线程池、I/O lane、eventfd 唤醒、nonblocking-read、异步收据或依赖命令的推测式合批。 | 原生中独立准入请求可共享一次实际同步；同一网络连接的后缀必须等待前一命令成功。两者对应不同合同。 |

W1 的 bde85466 历史基线来自 d7277dd6。该提交与 fc14d56a 的服务 Rust 源文件相同，研究 manifest/lock 另有差异。W1 的服务端数据只按其实际 ELF 计。原生冒烟也有自己的两个实际驱动 ELF。固定 Git 提交或版本号本身不会使这些二进制彼此等价。

审计分支的 CI 针对被冻结的生产 SHA 运行。用于记录测试的工作流和 research/77-independent-audit 只存在于审计分支。生产 PR 的源清单仍是原冻结清单。
