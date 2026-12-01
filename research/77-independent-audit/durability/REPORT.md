# 独立持久化审计

冻结源码 `ce9613752e4dcde5eaca050302e612e53300a7e2`，原生库采用 `persistence,fixed-clock` 特性。Rust 1.100.0、Edition 2024、x86_64 Linux；测试目录由本进程在 `/workspace` 的 `/dev/vdb` ext4 挂载下创建。编译输入、实际产物、完整分支输出分别在 `build.sh`、`build.log` 和 `results.json`。公共 API 探针 ELF SHA-256 为 `5a045de66e7cf5c479102ba312dada68647eea312397887a679f077360e3a2ea`。此 ELF 是本项审计程序，不是服务二进制。核查期间未改动生产源码。

## 发布阻断项：完整历史回放会重复获取一个仍由旧值持有的独占资源

普通 `DurableStore::open`、一个键、一次值插入和一次仅更新 TTL 足以复现。用户类型 `Exclusive` 是非 Clone 原生对象，序列化器只读取并写出其路径，反序列化器按相同 schema 打开文件并获取独占锁，最后由标准库 `File` 的析构释放。用户代码没有重入、panic、恶意输入、Hash/Eq 变更或自定义析构器。原生运行期只存在一份该资源。独立进程在重开之前和失败之后均成功获得这把锁，排除了其他进程持锁。

| 已确认的操作顺序 | 启动新进程后的结果 |
| --- | --- |
| 插入并 ACK | 只构造一次，成功打开，值可见 |
| 插入并 ACK，改变 TTL 并 ACK | 第一条 Put 成功获取锁。第二条 Put 的反序列化得到 WouldBlock，open 返回 InvalidData |
| 插入并 ACK，checkpoint，改变 TTL 并 ACK | 一条基底 Put 加一条 TTL Put，同样在第二次构造时失败 |
| 插入并 ACK，改变 TTL 并 ACK，checkpoint | 文件只剩一个当前版本，成功打开，值可见 |

四组均先正常退出写进程；每次打开前后 WAL 的 SHA-256 相同，逐帧验证了长度、反码及 CRC32。只要保留重复历史且使用原类型，上述失败即可阻止冷启动，即使程序从未崩溃。两个 ACK 及正确文件仍在，证据指向可用性和对象重建合同；没有观察到字节丢失。后来成功的 checkpoint 是正对照，不能保障两次 ACK 与下一次 checkpoint 之间任意时点的可恢复性。

冻结源码 `src/durable.rs:230` 中的 `set_expiration` 对有有效期限的对象写入完整 Put，以保持运行中 V 的身份。恢复端 `src/durable.rs:105` 对整个 frame 先执行 `postcard::take_from_bytes` 构造 `Vec<Operation<K,V>>`，之后才按顺序应用替换和淘汰旧对象。同一文件中的两条合法 Put 因而会要求同一独占资源同时存在两个所有者。该反例不需要局部 checkpoint 研究分支；默认原生 WAL 已可触发。

**资格**：暂缓将泛型 Sync 发布为允许同一 schema 的任意原生可序列化资源所有者都能重开。纯数据或明确允许历史版本同时构造的类型可以按本轮实际验证的合同评定。仅检查 trait bounds 和 schema 一致无法识别上述类型。若要保留泛型资格，此用例应在每个已 ACK 的前缀、干净关机和重开时恢复正确值及新期限，同时保持既有损坏拒绝、事务原子性和旧 WAL 兼容要求。若项目决定限制受支持的反序列化语义，应显式公布限制并调整资格；本次没有替项目修改合同。仅内存 Store 不执行恢复。字节服务采用 `DurableStore<Vec<u8>,Vec<u8>>`（`crates/nazo-state-server/src/engine.rs:7–8`），上述独占对象重建反例对这两种使用方式无直接影响。

## 实际故障检查

每组以两个已确认的完整双键事务作为前缀。检查点阶段按实际系统调用位置触发，各自独立执行一次进程 SIGKILL 和一次返回 EIO；在 EIO 组先验证原 handle 的普通读、动态读、事务、插入、checkpoint 全部拒绝，没有调用读/事务用户闭包，再由新进程打开。恢复检查读取两个键的具体值、确认探针后续键缺失，并验证一次新的写入成功。

| 触发点 | SIGKILL / EIO 结果 | 实际恢复 |
| --- | --- | --- |
| 临时文件第一次 fsync 前 | 两组进入目标调用，无 checkpoint ACK | 2 条原 WAL frame，105/205 |
| 临时文件实际 fsync 成功后、rename 前 | 两组进入 rename，无 checkpoint ACK | 2 条原 WAL frame，105/205 |
| rename 完成后、存储目录 fsync 前 | 两组进入目录 fsync，无 checkpoint ACK | 1 条新快照 frame，105/205 |
| 新双键事务 fdatasync 前 | 两组已写完整 frame，无事务 ACK | 106/206 同时恢复 |
| 新双键事务 fdatasync 实际成功后、向调用者返回前 | 两组均无事务 ACK | 106/206 同时恢复 |

十个故障组均命中所选调用，日志保留 `GATE` 行、进程退出值、WAL 帧和恢复结果。前同步阶段恢复未确认的完整事务是本文件系统和进程终止模型中的实测结果；合同也允许它整个缺失。EIO 为可控注入；内核缓存仍在。同一个 EIO 组内的各项 API 拒绝共同计为一次故障注入。真实设备写回错误和物理掉电仍待专门硬件验证。

## 源码审阅及证据层次

- `src/journal.rs:40,104,168,178,231` 表明启动时重建规范路径各父目录同步依赖，获取独立 `.lock`，校验/恢复 WAL 后同步文件与目录。每个事务独立 framing；短尾可裁去，完整坏长度反码或坏 CRC 失败。可信目录、兼容 schema、完整帧所需内存和诚实的同步层都属于前提。
- `src/commit.rs:40,78,117,132` 中取票、提取整批、推进完成票据受同一互斥量约束；成功同步后推进，失败/领导者 unwind 标记失败并唤醒等待者。一个被唤醒的调用者须重新检查失败与自己的票号。未确认事务的合法不确定性与同连接首错后未准入后缀分别判断。
- `src/store.rs:577`、`src/durable.rs:287,319,367,382` 在受影响的 shard 上保留保护，运行同步提交后才发布。checkpoint 以原有顺序取得全部 shard 写保护，编码存活对象，临时文件写入、同步、rename、同步目录后才接管。checkpoint 会阻塞操作。该判断与本轮真实边界注入相互补充。
- 原生默认打开和显式 FixedClock 打开使用各自的时钟映射；重开时的墙钟可靠性仍属前提。CRC 提供意外损坏校验；具体对象 schema 的可恢复性需要独立验证。
- 源码与 `af3f425` 的 `src/journal.rs` 和 `src/commit.rs` 字节未变。本报告的十个 syscall 故障组和四个对象恢复组都在冻结库实际运行。历史分支数据没有列入本表，没有新增形式化模型或模型证明。合同规定的跨引擎 ACK-crash、目录重试、完整工作区回归由总审计单独列账。

## 复核

先从冻结提交取得干净 checkout，使用 Rust 1.100.0 及已缓存的锁定 crate，在独立输出目录运行：

```sh
bash build.sh /absolute/frozen-checkout /absolute/empty-build
flock /tmp/nazo-state-round5-timing.lock python3 verify.py /absolute/empty-build /absolute/ext4-test-root /absolute/new-results.json
```

`verify.py` 的 14 个预定 oracle 中有两项明确期待 open 失败；“14 个满足 oracle”不能解释成全部发布条件通过。`results.json` SHA-256 为 `f25566e9bcdf5586a682eddce3e2b86ad6023abbe7b09af37fc8a6a9c3e67783`。
