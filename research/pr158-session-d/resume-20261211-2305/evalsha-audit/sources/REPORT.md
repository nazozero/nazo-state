# D：EVALSHA 原包来源、构建身份与恢复语义独立审计

## 结论与范围

审计通过。直接读取原 ZIP，未解包建立工作区，未执行产品，未重算配对性能、AA 门或直方图。最终 `receipt.json` 为 `valid: true`、10,233 项检查、零错误。独立 RESP/编译参数解析器的 15 条轻量对抗控制通过；它们是审计工具控制，不是额外产品测试。

审计只支持本次冻结产品的来源、构建身份及已观测的正常关闭/恢复正确性；性能是否改善、负控、低样本 P99 等由 root 的独立性能审计决定。未把 runner 的自报摘要替代原始日志或逐请求回复。

## 原包与冻结来源

- GitHub run `48806421592`，attempt 1，最终 success；研究 head 为 `cfff886bddb968a43f16c17a8ed3d1561f067fd5`。run 开始 `2026-12-11T14:48:48Z`，完成状态更新时间 `2026-12-11T15:15:00Z`。
- API artifact `16535332636`，`evalsha-performance-evidence`，10,909,813 字节。GitHub API digest 与本地原 ZIP 的 SHA-256 同为 `35a4e1fdabf7a48f169003921672e3f3f0c03bbd49747e4d208b8ed0775fd413`。API 投影保存在 `github-provenance.json`。
- 原包共 2,196 个唯一成员、展开大小 55,173,057 字节。库存声明 2,201 文件，其中实际上传的 2,193 个逐个重新计算字节数与 SHA-256，全部一致。另含库存本身和两个 workflow 控制日志。
- 八个可执行文件本体（parent/candidate 各 server、driver、startup、recovery）**未上传**。缺失集合与冻结 workflow 的八个排除项精确一致。ELF 和 rlib 身份是原 runner 哈希/字节收据；本审计没有本地 ELF/rlib 重哈希证据。全部八个 executable 的 runner 哈希和字节数已保留在 `receipt.json`，并明确注明边界。
- 冻结 parent `c390072ffdecf14382b3b8bde7f8c5929cbe1e28`（tree `b5755f96bc7ca87b29f6e121a2355d0f93a4c672`）；candidate `2afc8ddad56f3693881347242249506f7ea93fef`（tree `61950975dcbe05c138bdf571e0125151d3e0a1b5`）。原包 diff 与原生 Git diff 逐字相同：仅 `script.rs` +8/-5 和 source manifest +2/-2。
- 14 个共同工具/驱动文件逐字比对研究 head；三个生成文件额外与冻结 builder 的 Python 字面量比对。没有 import 或执行归档代码。

## 实际构建与共同 O3 正确性门

两臂各有 163 个实际 Cargo artifact、177 条 rustc invocation；从原 Cargo JSON 输出重新获得的 artifact 集合与投影一致，两臂全部依赖的 feature/profile/target 签名一致。Cargo.lock 与各自冻结 Git 相同。构建复用同一绝对 source/target 路径，保留目录重命名不改变实际编译路径。

runner 记录 rustc 1.100.0 (`0ef1bc386`, 2026-11-09)、LLVM 23.1.5、cargo 1.100.0 (`3acc79c0c`, 2026-11-05)。实际 rustc 参数和 Cargo profile 都是 O3、LTO off、debug 0、CGU 128；incremental 关闭。不是把 O0 测试结论转用于 O3。

| 实际运行库 | 实际 features（两臂相同） |
| --- | --- |
| nazo-state-server | default, probabilistic, sentinel, timeseries, vector |
| nazo-state | fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries, vector |
| omnilua | coroutine, debug |
| lua-stdlib | coroutine, debug |

这是冻结架构的完整默认产品能力加显式同一能力集合，不声称等同后来版本的 feature 切分，也不是 `--all-features`（冻结的研究性 `research-uring` 未启用）。`fixed-clock` 来自冻结 server 的正常依赖定义。

两个共同 exact 名称分别在每臂实际执行一次，共四次：

- `evalsha_identity::cached_script_identity_matches_eval_for_all_sha_spellings`
- `evalsha_identity::evalsha_hits_preserve_eval_lru_pins_and_script_flush`

每次原 stdout 均为对应唯一测试 `ok`、1 passed、0 failed、0 ignored、5 filtered。原 list 实有六个测试；命令包含 `--exact --test-threads=1`。实际测试编译为 O3，并链接与测量同一路径、同一 runner 哈希/字节的 product runtime；已独立比对 rustc 原始 extern 参数和 runtime 比较收据。测试源是冻结的 `tests/lua_runtime.rs` 内联模块，两臂源 SHA-256 都为 `a4e7975458d6bb53920201a984f0f5b3eedd9b9d35117fb264ba2b84e2d1a629`。

原始 workflow 研究源 manifest 门为 2,453 文件、零失败，24 条证据控制通过；两臂构建前后 manifest 门均为 2,426 文件、零失败。当前重新核了冻结 Git manifests、Cargo 配置/锁、变更源及公共测试源；**没有为再次检查历史归档 payload 而重新下载全部 2,426 个文件**。这是来源界限，不把原 CI 的整树检查冒充本地整树重检查。

## 16 条恢复流与真实回复

完整矩阵为两臂 × Embedded/TCP × Write/Sync × RESP2/RESP3，共 16 条流、32 次驱动调用。独立 RESP 解析器重新核验 752 条语义请求和 36 条 HELLO/INFO 身份请求，共 788 条 driver 请求及完整回复；同时逐事件核验 2,148 条 journal 事件及 412 个 TCP 接收 chunk。TCP chunk 累计字节必须等于最终原始 reply；HELLO proto=3、INFO PID 与目标服务及关闭收据一致。Embedded 的 RESP2/3 是同一公共编码入口选项，不扩张为两个不同网络栈。

每条流的写脚本固定执行 128 次运算，独立重算 checksum 为 391243；key 含 NUL/0xff，32 字节 marker 含 NUL、0xff、CR/LF。实际请求与协议逐字匹配，全部 32 个 EVALSHA ACK 的整数、计数和二进制 marker 正确。

每条流随后均验证：带预期错误的脚本先 INCR，错误返回后值为 33；EVALSHA_RO 拒绝写入并返回明确的 read-only 错误，GET 仍为 33；正常重开后值仍为 33，两个 script digest 不在缓存，NOSCRIPT 不改值；重载脚本再执行到 34；第二次正常重开仍为 34。

TCP 的八条流分别复用同一数据目录、启动三个不同 PID，共 24 次服务正常关闭。逐份 `server.json` 检查了原始 `SHUTDOWN NOW` 请求、EOF、空回复、退出码 0、无提前退出、无 forced kill 或 shutdown error。这 24 条关闭收据另计，不混入上面的 788 条 driver transcript 请求。Embedded 的八条流各实际核验两次正常 reopen。

范围仅为 **正常关闭与重开**。不宣称覆盖进程中止、主机故障或物理断电。Memory 模式的性能面板与 Write/Sync 恢复语义流用途不同，不据此声称持久化模式已经获得相同吞吐收益。

## 全部原始命令日志及复核方法

manifest 中 60 条命令均记录退出码 0、无 timeout/error；全部 120 份原 stdout/stderr 与命令收据 SHA-256 独立重哈希匹配。命令分组包括检出、source manifest、Cargo/rustc 构建、四次 exact、32 次恢复驱动及 AA/AB/分析入口。这里仅核验后者的退出和文件身份；不把分析器摘要作为独立性能证明。

可重复运行（只读 ZIP 和原生 Git 对象）：

```bash
python audit_evalsha_sources.py \
  --zip /workspace/scratch/62d50354bee5/evidence/evalsha-48806421592.zip \
  --repository /workspace/scratch/62d50354bee5/nazo-state-d \
  --github-metadata github-provenance.json \
  --output receipt.json
python -m unittest -v test_audit_evalsha_sources
```

最终入口为 `receipt.json`、`audit.stdout`、`audit.stderr`、`controls.stdout`、`controls.stderr`。开发期失败收据原样保留：第一次是审计器误把内联测试模块当外部文件，第二次是未处理系统 `proc_macro` 裸 extern；均属于审计工具错误，修正后完整原包复核通过，未改归档或产品。`receipt-third.json` 为加入 GitHub provenance 与额外 workflow 门前的成功收据。
