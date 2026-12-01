# 冻结候选的原生核心与依赖审计

原生 Memory 在本次 x86_64 Linux 验证环境中达到文档所列 API 的正确性验收条件。DurableStore 的通用发布需限定回调与资源类型。两条边界均使用冻结代码的外部调用方复现。网络服务和跨引擎性能另行裁决。

## 身份与构建

独立 detached checkout 为 ce9613752e4dcde5eaca050302e612e53300a7e2，Git tree 为 fe2861e3d4b7f3bc3c40deecf1aa9a2a5d17338b。读取了同 SHA 的 INTEGRATION.md、HANDOFF.md、criteria.json 和 docs/semantics.md。源码 manifest 130/130，工作树受版本控制的文件干净。编译器 rustc 1.100.0，commit 0ef1bc386059596dada8fb65b50425aab2ea637a，LLVM 23.1.5，cargo 1.100.0，Edition 2024。见 source.txt、rlib.sha256 和各外部驱动日志中的实际 ELF 哈希。

根 Cargo.toml 仅默认构建根成员。内存正常依赖为 hashbrown、parking_lot 及其平台依赖。libc 来自 parking_lot_core。持久化特性追加序列化、CRC 和 commit/journal。服务依赖方向为服务 → 原生库，服务启用 fixed-clock → persistence。根库禁止本 crate 使用 unsafe，依赖库各自有自己的 unsafe 边界。Memory 的依赖和代码路径均未引入套接字、协议、epoll、网络调度器、独立执行线程或异步 runtime。三份 dependencies 文本分别来自各自 Cargo 图，不能用工作区特性合并后的图代替独立内存调用者。

## 实际运行

| 检查 | 收据与观察 |
|---|---|
| 冻结库 no-default | no-default.log，55 通过，0 失败、0 ignored，含 3 个 doctest。配置关闭的持久化入口在此命令下为 0 项。 |
| 外部非 Clone 碰撞键/值、序位、指针与所有权 | native_oracle.rs 和 borrow-and-oracle.json。两命中、一过期、一缺失，全部同 hash、同 shard。穷举 0–7 长度的 21,845 种输入，并检查 8–64 各长度 32 组固定序列，总计 23,669 个查询。每一位置与原载荷地址匹配。65 项和写事务重复键均抑制回调。受控 panic 后 sweep、shrink 再检查 1 次，最终 remove 得回同一载荷并清空。 |
| 五种借用逃逸编译负控 | 针对 ordinary、prepared、dynamic、update 和 transaction，真实冻结 rlib 编译外部调用方。五条均因值引用生命周期被拒绝。可执行正控用同一组依赖和编译参数成功，详细 rustc 诊断见 borrow-and-oracle.json。 |
| 有限并发历史 | 冻结套件 tests/linearizability.rs:170 对 3 种分片数、64 个种子各跑 1 组实际并发历史。每组 3 线程 × 4 操作外加 1 个最后读取，顺序规范搜索允许的串行排列。过时读及撕裂事务为模型负控。这是对 192 组本次观察历史的检验，未穷举线程调度。 |
| 固定 RustSec 验证 | 从官方 Git 固定库 05e4504a7e156a2c313ce29dd5b4c15cd76ce1dc 的完整 crates 树核对 1,041 个目录。最终锁的 25 个 registry 版本（24 个名字）与历史输入的版本、checksum 逐项相等。3 个名字有对应条目，独立取回全部 7 个 advisory Git blobs，验证 Git blob SHA 后用 semver::VersionReq 1.0.28 重算 patched/unaffected 范围，0 active。advisory-source.json 固定路径身份和范围决策。范围仅限该库版本，未作未知漏洞、下游添加的特性/依赖或系统库的认证。 |

## 源码复核

| 合同 | 固定源码与结论 |
|---|---|
| 原生 Hash/Eq 与借用 | src/store.rs:181,263,375,482。随机默认哈希和完整 Eq 定位，prepared 保存 shard/query/hash，不缓存桶位或 V。查找和回调均受 guard 保护。K、V 均无需 Clone。prepared 的 Hash/Eq 身份必须稳定，用户 Borrow 表达与所借类型的 Hash/Eq 必须一致。 |
| 动态原子读取与 TTL | src/store.rs:111,282。0、1、2、全同键与通用分支分别核查。双键先取低编号再取不同高编号，通用分支将 route 按 shard 排序并对每个 shard 只取一个读 guard。全部 guard 在位后首次遇到 TTL 时读一次 Instant；该时刻供所有项共享。去重后按原下标逆向展开，重复和缺失保留。64 个不同键的二次相等比较是有界工作。 |
| 单键和事务 | src/store.rs:500,577。FnOnce 在保护内生成更改。有效 Hash/Eq 下重复写键在调用前拒绝。写事务按递增 shard 顺序获取所有 guard，用一次受保护的 now，hook 成功后再发布。插删使该 shard 的后续缓存桶号作废并重新查找，guard 全部释放后才析构旧值/记录。替换和删除取回原生对象。 |
| 错误、panic、Drop | src/store.rs:519,623,688。普通事务提交错误先释放 guards 再同步析构变更及返回值；单键错误和用户序列化 unwind 可能在 guard 中析构。回调 panic 在提交前展开。外部副作用、内部可变性、Hash/Eq/Drop panic 或重入不在回滚合同内。用户回调不能重入同一 Store。 |
| 精确可见与回收 | src/store.rs:90,131,427,700,753。可见条件是 now < deadline。保守最早期限只筛选需要扫描的分片；变更在写锁下记录，sweep 在 shard 锁下再次检查摘要，旧摘要可引发空扫；到期对象先移出表、放锁后析构。shrink 可搬移分配，保留逻辑值/期限。resident_len 逐片观察，可能包含过期项。 |
| 失败时的读取 | src/durable.rs:55,166,182。普通及 prepared 读在 guard 内检查健康后执行用户回调。动态读取在进入用户回调前及放锁后各检查一次，后一次失败不能撤回回调副作用。失效可在检查之后并发发生。 |

## 已复现的持久化发布边界

**在途写回调在已确认的持久化故障后仍可能开始。** poison_window.rs 使用保持稳定的 Hash，只在当前线程首次 hash 时等待。在真实目录下令 checkpoint.tmp 成为目录，checkpoint 返回 EISDIR，再独立读确认已 poison，随后恢复在途调用。update 与 transaction 各执行一次用户回调并返回 Err。普通和动态读均 0 次。四个 case 的 WAL 前后字节相同，重开为原值 7，第二键缺失。取得初始健康检查之后才进入 hash/guard 的窗口见 src/durable.rs:292,372。对已经 poison 后才开始的新操作，初始检查仍能拒绝。要求所有已知 poison 的在途写回调均被抑制时，此版本不合格。若合同仅承诺提交/发布与读回调检查，应单独告知写回调的副作用边界。判据为已确定失败后释放准入屏障，在途写回调计数应为 0，且 WAL、重开值保持原状。

**有效 WAL 可能无法重建具有排他生命周期的非 Clone 值。** unique_reopen.rs 的对象序列化为标识 42，反序列化只允许一个活所有者。insert 后 set_expiration 成功写出第二个同值 Put；close 后活实例为零，重开第二次反序列化时前一帧的对象仍驻留，得到 InvalidData。尾随成功 Delete 仍在更早的重复 Put 处失败；单 Put 或成功重写 checkpoint 后均只构造一个对象并恢复。检查范围是可观察资源排他性，示例无恶意字节、无破坏哈希或非正常析构。该问题在原 WAL 已存在，不能将研究分支的 checkpoint 作为其触发条件。此组与持久化审计交叉验证，最终汇总只计一次反例。若发布覆盖此类资源，判据为在同一资源许可条件下成功重开并获得最终值/TTL，尾随删除可恢复为空，所有资源最终释放。若限定为可重放、允许历史对象短时共存的 schema，应显式写明。普通服务字节值不具有这个排他限制。

## 重现

从固定 SHA 的独立 checkout 运行以下根测试，设置独立 CARGO_TARGET_DIR 并使用 rustup toolchain 1.100.0。外部源码只读取冻结库。运行过程中未改动生产源码。

```sh
rustc +1.100.0 -vV
cargo +1.100.0 tree -p nazo-state --no-default-features --locked --offline
cargo +1.100.0 test -p nazo-state --no-default-features --locked --offline
```

外部探针的独立 Cargo 项目使用 edition=2024，dependencies 表中 nazo-state 指向冻结源码并启用 persistence，serde 使用锁定版本、特性 derive。将 poison_window.rs 和 unique_reopen.rs 分别放入外部项目 src/bin/，固定相同 registry 版本和 checksum 后用 cargo +1.100.0 build --locked 运行。每种模式分别使用新的空目录作为第一个参数。第二个参数 poison_window 为 update / transaction / read / read_many；unique_reopen 为 one_put / two_puts / checkpoint / delete_after_renewal。两个探针在真实 OS 文件接口上执行，但 /tmp 是 tmpfs，此组只判断文件操作错误传播、恢复解码和对象生命周期。borrow_compile.py 接收收据路径、Cargo target 和内存库 rlib，使用与测试相同的 Rust 1.100.0。结果均为功能观察，无性能排名、硬件掉电或任意用户实现的普适性证明。
