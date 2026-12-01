# #33 共享更新归因检查点

2026-12-01。以 af3f425 为生产基线，在独立研究分支完成 66 个新实验进程、476 个处理条件、524,812,288 次计入区间的公开操作或对应诊断操作。预热、初始化、最终验证均另计。该数字包括独立抽样和正确性审计，不能当作无扰动吞吐样本量。生产源码没有改动。

| 行交付 | 内容 |
|---|---|
| [完整结果](RESULTS.md) | 四分片持有者、同键交叉放置、Keep 干预、单 vCPU、开放到达、采用边界 |
| [各实现源码](SOURCES.md) · [正确性与物理成本](COST-MODEL.md) | Nazo、官方 Kevy Embedded、Redis、Valkey、Rust 两种写锁、ELF、过期与原生生命周期边界 |
| [继承的 #33、U、F](inherited/INHERITED.md) · [P2 原件核验](inherited/P2-RECOVERY.md) | P1–P11 有效结论、恢复 P2 原提交及原包，U b780a049 原始四轮复算，F 21e93bc9 的普通路径约束 |
| [双引擎 44 进程](routing/protocol.md) | 264 条处理结果、44 条进程命令、闭环和固定到达、真实分片/地址及精确返回审计；原始输出包含处理级统计而非完整请求流 |
| [Nazo 9 进程](probe/README.md) | 108 条处理结果，全部 1,179,648 条抽样记录及分段时钟收据；六个四 vCPU 进程及三个单 vCPU 进程 |
| [Nazo 同键交叉 13 进程](split/README.md) | 104 条处理结果、两表 256 分片、80 个完全相同的键、每表 20 个非空分片且每分片四条；六轮无逐笔时钟、六轮独立采样、一轮精确返回 |
| [制品摘要](SHA256SUMS) · [校验程序](verify.py) | 精确归档字节、路由真值、计数、各处理完整性 |

**交付 F。** 优先检查应用中真实的共享键与独立键共用分片的频率，继续以默认安全哈希、原生借用、一次回调、混合读写及有限多键原子性为普通路径边界。本轮正向对照依靠控制放置来移除独立键共享写锁的条件，尚无能在普通负载中自动获得这一收益、又无新成本的通用生产改动。P2、公平交接、通用 CAS、单一所有者线程均没有新晋级依据。

**交付 U。** 保留原四键同起点的吞吐与 API P99.9；16 键四分片共享的闭环 P99.9 中位次序相反，新开放负载也有不同尾部顺序。记录实际分片、键与写者归属，分别报告闭环、到达、完成和排队。硬件迁移次数、真正锁等待的时间占比、NUMA 距离和宿主调度分解仍未测出，当前证据不支持直接替代三种引擎的总体判断。

固定生产与交接提交见 [af3f425](https://github.com/nazozero/nazo-state/commit/af3f425c13d345e168eddb91dec60ee53baee237)、[U](https://github.com/nazozero/nazo-state/commit/b780a0495f8b3f1afc230bdcc38a8dda43ebc701)、[F](https://github.com/nazozero/nazo-state/commit/21e93bc92a475225f3ee62fd912637cc0e1ce19c)。从仓库根目录核验：

```sh
python3 research/33-shared-update/verify.py
(cd research/33-shared-update && sha256sum -c SHA256SUMS)
```
