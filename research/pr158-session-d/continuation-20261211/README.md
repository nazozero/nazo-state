# 会话 D · 精简检查点及已完成证据

核对截面：**2026-12-11 14:12:23 UTC / 22:12:23 Asia/Shanghai**。这是增量检查点，不替换前期研究与反例。只加入已结束的 warm COMMAND 与 mixed embedded 原始资料，pending 项没有成功/性能结论。

## 版本与有效继承

| 对象 | 已核身份 |
|---|---|
| main | `6b95449d493b72690265a5ec23ec0c7dcad1bf8e` |
| PR #158 head | `ff77e624151ad976ce7ef4440fe2a95b3e96c507` |
| 本次结果工作树继承父 | local `3969055602e0c0b1c804f8543172109368b666eb` |
| 暖目录研究 | remote `adb4e31aab1dc533341c483258ff93bae0148d1d`，tree `e77079f0576a3a524014c5ff0a6bf9402e5a9e12` |
| 暖目录固定生产对 | `646642035c36eba606498fa7ecc3f091f1c7af98` → `3275445c947e484031b6cca34f038b63c3541c50` |
| mixed 门固定源码 | `d567519f7defc548a15f54d1ed302cc69a675e8c` |

继承父已含 `lifecycle-capability-completed-20261211.md` 与原始归档。该 local 结果提交在本次接管时尚未发布，不可丢掉它而直接从更早远端结果头起步。旧 bootstrap、hooks、borrowed bridge、metadata、最小 eager worker、FCALL host-details 等已完成研究不重复；各自采用边界与反例仍见上级目录。

## 本次已完成

### 暖公开 COMMAND 目录

[run 48789396037](https://github.com/nazozero/nazo-state/actions/runs/48789396037)，artifact `16526117243`。独立 **22,823 checks / 0 errors**；192格、8/8 AA先过门后开AB；所有6对和不利观测保留。完整目录461顶层/693总项，公开完整响应由冻结源独立重建并匹配192次原上报长度/摘要。

E/FCALL ACL吞吐+5.62%、CPU−5.32%，六对全部同向；E/T native calls吞吐+2.51%/+1.97%。T/loop吞吐−2.39%、CPU+2.02%；E/GET P99+4.36%。旧as-is calls/ACL RSS下降11.86%～15.40%，暖目录后为−0.56%～+0.83%；因此不能宣称通用内存下降。旧TCP/Write/GET校准失败不被新Memory研究覆盖。

详细表及限定见 [warm-report.md](warm-report.md)。O3/off/debug0/CGU128、163组实际artifact签名、四次公开O3 oracle均核实；不是默认ThinLTO性能、持久化性能或全局帕累托结论。

### mixed embedded 六次精确门

[专项 run 48789452506](https://github.com/nazozero/nazo-state/actions/runs/48789452506) **失败**，artifact `16525036114`。独立 **2,840 checks / 0 errors**；full三项通过；no-Lua Search/Patch两项通过，Memory一项真实失败。普通TTL/PTTL/EXISTS/TYPE之后FREQ实际11，原断言期望9不变。静态归因是既有Memory的expiration/ttl缺少no-touch scope；该文件在早期基线、eager父及PR头逐字相同，不能把它归因成Lua feature新改坏了Memory源码。

[普通 CI 48789452465](https://github.com/nazozero/nazo-state/actions/runs/48789452465) correctness/release成功，optimized/native-service跳过。普通141份目标/配置摘要全部0 failed，不覆盖专项no-Lua失败。门实际为O0/debug1，no-Lua严格Clippy通过，实际OUT_DIR生成源码6份/3份已保留。完整范围见 [mixed-report.md](mixed-report.md)。

## 尚未完成：只记录身份与下一步

截至以上截面，以下按已观察状态记录；尚未审计的成功元数据不提升为实际验收：

| 研究 | 已发布头 / tree | 正在运行 | 下一步 |
|---|---|---|---|
| 完成FCALL宿主释放的hot/idle成本 | `f6773795f7d82cac71ca508bf50da449e8b961c5` / `b577bd96` | 专项 `48798468926`；普通 `48798468749` | 收原始产物，分别核hot/idle的AA与完整性；无条件化门不启动或解读AB |
| EVALSHA命中身份复用 | `79c3eb53cead5c97f9b92aca40cd273b2f5b3cf2` / `922657f34` | 专项 `48798156170` success元数据待原产物审计；普通 `48798155943` 进行中 | 核共同父/候选具名执行与源码身份；未审计前不提升为验收通过 |
| Memory metadata no-touch | 父 `1b07b3dda8657cc82cd1c77199a5e6f34332da15` → 候选 `724e2e5f674772ff5318de7021b8a2e3c169fc8f` 已发布 | 专项 `48799475026`；普通 `48799474901` 进行中 | 维持期望9；full/no-Lua使用相同ordinary oracle，实跑父反例与候选 |
| Lua完成队列ready提示 | [D协作评论 7623057077](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7623057077) 已与A/C协调 | 源候选仍审查 | 先审所有权、lost-wakeup与普通路径成本，不能写收益 |

A负责共享架构与最终集成。保留纯 eager 能力链；不重引入尚未整体接收的lazy worker，不把功能关闭门、普通CI和性能门混记。性能继续使用独立hosted runner、固定完整功能、连续资源锁和公开Embedded/TCP路径；共享本机不运行产品构建或性能负载。

## 无损资料与复算

[evidence-index.json](evidence-index.json) 给出外部SHA、包大小、原ZIP身份与结果边界。两个包都小于5 MiB；原ZIP容器字节完全保留，不再双存展开副本。每包的`MANIFEST.json`逐文件记录bytes/SHA256；首版审计错误、真实测试失败、原分析器输出和完整原日志都保留。测量/测试ELF原本未上传，只能核runner记录，不能称本地重哈希。

先验证或恢复：

```bash
python research/pr158-session-d/continuation-20261211/verify_evidence.py
python research/pr158-session-d/continuation-20261211/verify_evidence.py --output /absolute/new/recovered --expand-originals
```

恢复后的审计入口：`recovered/warm/audit_warm.py`与`recovered/mixed/audit_mixed.py`；`warm/raw/`及`mixed/mixed/`由原ZIP恢复。逐对数值在各自原始JSON，不需要重新运行服务。

审计代码逐字保留了原执行路径。迁移复算时，在独立副本中将两份代码的`REPO`设为具有固定Git对象的仓库；warm的`OLD_ARCHIVE`指向前期原始metadata ZIP。该ZIP可用上级`assemble_bridge_evidence.py --output /absolute/previous-artifacts`恢复，文件名为`bridge-metadata.zip`。warm本地研究名`a9ebe074`与remote `adb4e31a...`的tree相同，发布收据在`warm/publication-receipt.json`；若本地名不存在，可将仅用于Git源读取的该名及`publication['local']`树查询改用同收据remote，不能改计算/门限。mixed的`HEAD`源比对须使用本次冻结eager树或其逐字相同Memory源，不能用后来修改过Memory的新HEAD代替。归档首版脚本及摘要保持不变。

本包不改变生产源码；后续试验只追加独立增量，不重写本次原始观察。
