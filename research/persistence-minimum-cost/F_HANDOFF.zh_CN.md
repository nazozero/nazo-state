# 给 F 的吸收边界

研究 Issue：[#49](https://github.com/nazozero/nazo-state/issues/49)；独立 PR：
[#55](https://github.com/nazozero/nazo-state/pull/55)。
性能结论和采用范围见 [完整报告](REPORT.zh_CN.md)；本文件说明如何保留 F 的已有成果。

## 最小生产补丁

相对主线 `306d40af3cbf2fa591ddc7735064078ce2000903`，仅改变
`src/journal.rs` 和 `src/durable.rs`，共 71 行新增、22 行删除。
正式测量源为 `64edb1cb2b4b1203873b284272819c745368bd77`；这些生产字节与
`a7d808c25b557201ec0f252f1a5d388e6c9b769c` 相同。

1. 用标准 `write_vectored` 提交既有 header/payload，最多聚集四个已经就绪的
   transaction frame；栈上八个 iovec，不拼接 payload，不新建队列，不增加等待。
2. 正确推进短写、重试 `Interrupted`，对零进展及其他 I/O 错误沿用 fail-stop。
3. 仅在第一次遇到带 TTL 的 Put 时取得一对 wall/monotonic clock，同一事务复用。
   普通 Put/Delete 不再执行这两个持久化层时钟读取。核心可见性时钟继续保留。

格式 `NZSTATE1`、每事务 20 字节 frame header、CRC、Postcard、同步次数规则、
同步后发布、锁顺序、ticket、故障后关闭服务、严格恢复、快照替换协议均保留。
组提交仍由原有 `Committer` 实现。四个 frame 不是一个新的原子事务。

## 已完成的 F 集成验证

固定验证对象是公开分支 `research/42-complete-engine-round8` 的
[`b5ef6e8db9dd6e26e99fada09f953e92ec076ec0`](https://github.com/nazozero/nazo-state/commit/b5ef6e8db9dd6e26e99fada09f953e92ec076ec0)。
该检查只说明这个公开快照；当时 #42 仍将 F7 标为最近完成轮次，不代替后续 F 的验收。

两文件 diff 在隔离 worktree 无冲突应用；`cargo test --all-features --locked --offline`
通过 57 项普通测试和 2 项 doctest，3 个 subprocess 入口按设计 ignored。
`src/store.rs` 字节完全未改；F 的 TTL 汇总、首次查询位置复用、旧值回收复用和
P 的锁外析构继续保留。`durable.rs::insert_if_absent` 的 P 修复也字节不变。
命令、逐项结果、源码和日志摘要见 [集成证据](evidence/f-handoff-check.json)。

### 后续公开快照的只读复核

F8 后续公开到
[`07b1222ac2105819efd50929e14a01e288ea2a23`](https://github.com/nazozero/nazo-state/commit/07b1222ac2105819efd50929e14a01e288ea2a23)。
分别查询两个固定提交的 GitHub Contents 元数据，确认下列八项的 Git blob SHA
逐项相同。这一结论不依赖 compare 接口可能截断的文件列表；下表是共同 blob，
不是对新快照重新执行测试的收据。

| 文件 | 两个快照共同的 Git blob SHA |
|---|---|
| `src/commit.rs` | `242109784d2474a6f8b00353d10b589bf5a75ba2` |
| `src/durable.rs` | `21ae6f32c63eff1c2f94c38756ce0ab13194dc57` |
| `src/journal.rs` | `914e2c5134e2fa54d4c441e158555abe688b8085` |
| `src/lib.rs` | `14fd08c659c9e408152fa2e2f889d0990c2bdec4` |
| `src/store.rs` | `0e1bf8c1ba2c61c128541f034e55c4ee5c0cc3f7` |
| `Cargo.toml` | `b78435914d88c07a5ef641b4165fa141928717d5` |
| `Cargo.lock` | `699ca52447da51e0388acac090adc21f30d8156b` |
| `rust-toolchain.toml` | `87cd0e8bf775c8a63f40ba57bba6088064a387fc` |

复核入口：[旧 src](https://api.github.com/repos/nazozero/nazo-state/contents/src?ref=b5ef6e8db9dd6e26e99fada09f953e92ec076ec0)、
[新 src](https://api.github.com/repos/nazozero/nazo-state/contents/src?ref=07b1222ac2105819efd50929e14a01e288ea2a23)、
[旧根目录约束](https://api.github.com/repos/nazozero/nazo-state/contents/?ref=b5ef6e8db9dd6e26e99fada09f953e92ec076ec0)、
[新根目录约束](https://api.github.com/repos/nazozero/nazo-state/contents/?ref=07b1222ac2105819efd50929e14a01e288ea2a23)。

因此此次公开推进没有改变所检查的生产字节、依赖或工具链约束，也没有改变两文件
补丁的目标内容；既有吸收方法和保留 F/P 改动的要求继续适用。**57 项普通测试及
2 项 doctest 仍准确归属于 `b5ef6e8…` 上应用补丁后的那次执行**，不能写成在
`07b1222…` 上新运行了同一测试，也不能据此继承新研究程序的性能结果。

新快照的 [SIGKILL 结果](https://github.com/nazozero/nazo-state/blob/07b1222ac2105819efd50929e14a01e288ea2a23/research/42-complete-engine-round8/crash/RESULTS.md)
报告四引擎共 12/12 个单写确认前缀场景通过，实际 owning process 均被 SIGKILL。
其中 11 个场景恢复了一个完整但未观察到 ACK 的新版本，符合不确定提交规则。
这增加的是指定进程终止边界的 ACK 下界证据，不是事务崩溃原子性、I/O 失败等价或
物理掉电证据；没有否定本研究的 Kevy 跨日志部分恢复与错误后可见性反例。

新快照的 [外部语义审阅](https://github.com/nazozero/nazo-state/blob/07b1222ac2105819efd50929e14a01e288ea2a23/research/42-complete-engine-round8/audit/EXTERNAL_SEMANTIC_REVIEW.md)
还明确区分最终 64 项接口准入、此前 LOADING 失败及旧 ELF，修正资源缺失不能计零、
维护完成计费、真正改变值的写入 oracle、服务器身份/配置核验和自动 AOF rewrite。
这些是 F 自己的研究证据，不能算作 D 的新增测试。F 的 **durable tx2 仍被拒绝**；
其内存 tx2 是双键 `+1/-1`，RESP 使用 Lua，与 D 的同步持久化双键盲写及单 `MSET`
是不同工作负载。F 同样将 durable tier 限于无自动压缩的成功追加路径，并明确
clean reopen 不证明响应时持久化。上述结论与 D 的比较边界相容，不改变 D 的
错误、完整性、目录生命周期或实际硬件证明范围。

## 吸收方法

使用已保留的 [两文件补丁](evidence/f-handoff.patch)，或从固定源导出相同 diff：

```sh
git diff 306d40af3cbf2fa591ddc7735064078ce2000903 \
  64edb1cb2b4b1203873b284272819c745368bd77 \
  -- src/journal.rs src/durable.rs > persistence-minimum-cost.patch
git apply --check persistence-minimum-cost.patch
git apply persistence-minimum-cost.patch
```

应按 hunks 应用，不能用 D 的整个 `durable.rs` 覆盖 F 的文件，否则会覆盖 F 已有的
P 修复。整个研究分支还包含冻结基线、对照程序和证据，不是 F 生产路径必须引入的依赖。
研究工具链固定 Rust 1.100.0、Edition 2024。

若 F 在上述快照之后继续修改同一区域，先检查语义和冲突，再在新的 F 固定源上运行
现有测试与同一端到端矩阵。已做过的集成正确性检查不能自动推出 F 的端到端性能。

## 判读要求

候选和冻结基线之间保持完整原合同。外部引擎只在文档明确的共同成功路径和选定原子写
范围内比较；Kevy 的错误后可见性及跨分片恢复、Redis/Valkey 的增量 AOF 完整性格式
均有边界，见 [对照矩阵](COMPARABILITY.md)。

完整矩阵保留三轮的所有速度、CPU、RSS/PSS 和尾延迟结果；吞吐改善不能抵消未解释的
P99.9 退步。快照和恢复单独计费，端点内存不能称峰值。实体掉电、裸机独占和设备缓存
诚实性未由本研究证明。采用结论必须以完整报告中的实际结果及目标工作负载为准。
