# 会话 F：Sentinel 生产提交续接复核

复核时间：2026-12-11 12:50 UTC / 北京时间 20:50。仅读取 GitHub、源文件和已完成 CI 的原始日志；未重复构建、运行数据库或执行性能实验。

## 实际断点

最新评论停在“正拆生产提交”，但对应工作已经完成并推送：

- 分支：`research/pr158-session-f-sentinel-incarnation-fix-20261211`
- 产品提交：`83d3524db8f5baa29acd6bff16f3df7a8d0da430`
- 父提交：`4b416d3c74691510a3a2bec69d119de93d9d2979`
- 产品 tree：`efa00016c1f4fcbe7be9f7cde11d1b1a7258e314`
- 本地 `publish-f` 工作树清洁；GitHub ref、Git commit API 与本地 tree 相同。
- [该精确产品的 CI 48780281489](https://github.com/nazozero/nazo-state/actions/runs/48780281489) 已完成 success。

因此无需重复推送 83d3524，也无需重跑同源专项。A 可以按本文件的真实边界审查集成；新的组合树仍应按其实际功能图验收。

## 已核实的执行

### 共同 O0 研究

原研究 `7a5a45de` / run `48776336813` 的完整 ZIP 已在产品提交中保留。SHA-256 为 `11d711364e20c506662b5798ababc0117cc198d7f65040573fbbd498c1348953`。

本轮重新执行已有离线 verifier：**2272 项核对、0 失败**。核对 51 个 ZIP 成员、父候选各 520 个源码输入、实际 Cargo features/profile、20 个 exact 执行与日志、共同 oracle 字节及完整 lib 总结。父版 8 正控通过，2 个新生命周期断言准确失败（退出 101，无外层超时）；候选 10/10，完整研究 lib 166 通过、0 忽略。

研究包不含 ELF 本体。记录的二进制 SHA 只在构建/执行收据之间核对，不称为本地重哈希 ELF。

### 精确生产 CI

已完整读取并保留两个 job 的原日志：

| Job | ID | 结果 | 实际范围 |
|---|---:|---|---|
| correctness | 149966599441 | success | 2492 项 source manifest、纯 Rust 依赖审计、fmt、全 workspace/all-targets/all-features Clippy `-D warnings`、core no-default/persistence、workspace all-features、已存在的单项/组合 capability-off TCP 与 embedded 门、验收工具 |
| release-correctness | 149966599828 | success | 同一 2492 项 source manifest、默认 ThinLTO release 构建、27 个 Linux admission 控制、grouped WAL 顺序、Write prefix/service、directory sync/retry、bounded batch 故障门 |
| native-service | 149966601696 | skipped | 未计入通过 |
| optimized-correctness | 149966602153 | skipped | 未计入通过 |

实际生产 server lib 总结是 **166 passed / 0 failed / 1 ignored**。两项 incarnation、两项 peer identity、四项 timeout、两项 transition 共 10 个 Sentinel 测试在生产日志中均有具名 `... ok`。生产 CI 与先前研究 O0 的 ignored 数不同，分别保留。

Native `write_contract`、`owned_many_durable` 故障 ELF 的命令没有 `--release`，它们仍是 debug。默认服务的 ThinLTO 构建不能把这些 Native ELF 改记为 ThinLTO。

本轮新增 `verify_production_ci.py` 对保留日志、remote API 收据及 Git 对象作只读复算，实际完成 **564 检查、0 失败**：包括实际 checkout SHA、逐 step 成功、日志 hash、所有具名 Sentinel 测试及全部 **520 个研究候选源码输入与生产提交逐字节相同**。

## 生产语义审查

1. `State::next_incarnation` 在既有 State mutex 内 checked-add；只在有效的新 MONITOR 即将插入时分配。REMOVE 不回退计数，保存失败也不回退。u64 耗尽返回错误而不重用标识。身份对单个 Sentinel 实例唯一，不冒充集群 epoch。
2. `#[serde(skip)]` 同时用于 Master 身份与 State 计数。反序列化从零值开始；`open` 在监控线程启动前为已恢复的全部 Master 重新分配身份。原配置重写/rename/fsync 顺序未修改。保存 JSON 不含新字段已有实际断言；耗尽与每个重开初始化分支未由新增两个 oracle 单独运行。
3. Worker 每个名字保存一个 Group，含当前 incarnation、peer map 与 ask timer；身份变更替换整个 Group；轮末以 live State 再核对并删除失效 Group。没有历史 incarnation 队列，没有跨生命周期 transport 复用。稳定名字和无关名字保持原连接，实际测试已核验。
4. 节点 INFO/健康/发现回填在最终 State 锁下检查 incarnation，位于事件和持久化更新之前。quorum 的重新读取入口和最终应用均检查身份。内部 HELLO 验证源 owner 与 payload 指向的目标 owner；外部 PUBLISH 的既有 HELLO 协议路径不增加字段。
5. `advance_owned` 在入口、abort、phase 更新、promotion 持久化和 finish 应用处检查身份；finish 继续使用已有完整 failover 身份比较。未增加每普通数据库命令上的同步，新增成本属于 Sentinel 监控路径。没有性能实测，不能把源码分析写成吞吐/占用收益。

## 必须保留的边界

- **不是同步取消 I/O 合同。** Worker 在一次 monitor 开始时检查 live owner，此后一个旧 round 可继续其节点遍历。REMOVE 发生后，旧快照对应的后续 PING/INFO/订阅连接仍可能开始；`advance_owned` 开始后发生 REMOVE 时，已有控制序列也没有取消屏障。本提交保证的是结果不进入替代 Master、cache 不成为替代生命周期的 owner，而不是 REMOVE 返回后零旧 RPC。相比“只有已经发出的 I/O 才可能完成”，这个描述更准确。未执行新的复现负载。
- **SET/RESET 不是新生命周期。** 改 auth、命令 rename、quorum、timeouts 或 RESET 不改变 incarnation。`Peer::connect` 在实际连接使用时看到 auth 改变会替换 Peer；但旧 round 的结果仍属于相同 monitor identity。此次不能宣称所有配置版本回填已隔离。这个范围在原生产 README 已明确排除，本轮未将其包装为新已验证缺陷。
- **身份 guard 不穷尽每个 failover 状态的组合。** 两个新增运行 oracle覆盖旧 INFO、quorum、HELLO 和同 auth peer/timer 复用；它们没有独立驱动每个 advance 阶段、每个持久化失败点与身份耗尽。
- **清理时点取决于后台 round。** 同步 peer I/O 和轮末 prune 沿用既有工作方式；没有取得 REMOVE 后固定时间的清理上界，也没有提出所有监控节点数量下的 P99 结论。连接关闭在 Group drop 时发生。
- Sentinel 事件脚本队列是已有独立有界队列（256 pending、16 active，Drop 会 kill/wait）。本提交没有把之前入队的事件按 incarnation 取消；正常生命周期改动不应无依据改写既有事件语义。
- 无需为了发布本提交重复已过 CI。A 接合到新能力树时需保留 Sentinel-on 正控和 Sentinel-off 真裁剪门；如果另开展配置 revision 或监控取消语义，必须作为独立实现与独立验证，不混入这项已完成修复。

## 复算

```sh
python3 -B verify_production_ci.py --repo /path/to/nazo-state --output /tmp/sentinel-production-review.json
```

repo 需含 `83d3524` Git 对象；脚本读取其已经提交的原始研究包，不要求 checkout 该分支。结果不执行 Rust、数据库服务或 benchmark。
