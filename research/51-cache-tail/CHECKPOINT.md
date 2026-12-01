# U13 · 通用引擎的开放负载、维护成本与恢复服务

基线 af3f425c13d345e168eddb91dec60ee53baee237。沿用 Rust 1.100.0 和 Edition 2024。生产源码零改动。完整的新实验覆盖普通工作集、原子操作与持久化的负载曲线；热点与 TTL 提供可证伪的局部诊断。

## 可独立复验的第一个结论

固定 256 分片，131,072 条 64 B 堆值，同轮克隆同一随机安全哈希。给 1,310 个键设置一个近期限，在期限之前全部取消或全部续到远期。旧期限过后调用公开 sweep。六轮取消、续期的检查数中位数均为 130,561.5，删除数均为 0。墙钟中位分别为 1.918 和 1.887 ms。直接设置远期的分支检查 0 条，随后的第二次 sweep 四种情形均检查 0 条。每轮核验全工作集。基于同一个 RandomState 独立预测逐轮实际涉及的分片和记录数，96/96 个对照精确匹配。实际删除在解开该分片写锁后析构。一次维护的累计时间不能充当前台请求停顿。

运行 `cargo +1.100.0 run --locked --release --manifest-path research/51-cache-tail/sweep/Cargo.toml`。绑定可用的单一 guest CPU 可复现该测量条件。数值记录见 evidence/sweep-witness.csv。不同环境中的时间允许变化，实际检查数应与对应哈希映射的预测严格相等。

完整交接见下表。

## 本轮完整归档

已完成 444 个通用开放/无节流曲线进程、54 行同实例四键争用记录、65 个嵌入式热点与 TTL 进程、两个连续再生进程合计 480 个秒窗、18 个 TCP 部署负载点、36 次嵌入式及 12 次 TCP 进程启动到正确服务测量。不同项目含诊断和 no-op，不能相加当作同一组独立重复。总报告给出结果范围、采用决定和普通部署语义。C 的跨环境独立复验、八小时实跑和冷设备恢复保持开放。

| 要复算什么 | 入口 |
|---|---|
| 全部提交制品和实验行数 | `python3 research/51-cache-tail/verify.py` |
| 单/四调用者、内存/同步、容量、CPU、RSS/PSS 与 P95/99/99.9 | [曲线复现与数据](curves/README.md) |
| 每线程键归属与共享四键 | [争用的独立计时/抽样/序列校验](contention/README.md) |
| 热写、续期、集中/分散到期、默认与手动维护 | [运行方法](embedded/README.md) |
| 同一实例反复更新/回收 | [240 秒实测与 8 小时执行参数](sustained/README.md) |
| 各持久化模式的可用性 | [嵌入式](restart/README.md) · [独立 TCP 服务](deployment/RESP_RECOVERY.md) |
| 外部开放负载的生成、队列、RTT 与排空 | [Redis 与 Valkey](deployment/RESP.md) |
| 机制与继承证据 | [版本固定的源码表](ENGINE_PATHS.md) · [此前检查点](INHERITED.md) |

单独核实的首项扫描见证已经[交给 F](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7308847701)、[S](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7308848956)、[C](https://github.com/nazozero/nazo-state/issues/74#issuecomment-7308848357)。独立复验优先级为（1）同一个真实四键计数工作集、相同总返回值与工作量，线程独占与轮转是否再现排序切换；（2）同一同步 ACK 合同、同绝对 3,408/5,453 次/s 下的截止完成率和端到端排空，加入本机容量校准；（3）预测 examined 精确一致、续期后零删除及语义不变；（4）全状态恢复门和跨多个回收周期的驻留、吞吐及尾部。公开所有不利重复。数据与环境收据可用于验证路径，不替代另一台机器的实测。
