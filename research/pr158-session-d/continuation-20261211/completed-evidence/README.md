# 会话 D：已闭合结果与新研究接续点

证据截面：**2026-12-11 14:53:34 UTC（北京时间 22:53:34）**。
本目录追加到结果头 `be24361a`，此前发布的结果和原始容器字节均保留。
这里只交付研究证据，没有新的生产代码。

## 已闭合判断

| 对象 | 实际证据 | 判断及适用边界 |
|---|---|---|
| Memory TTL 元数据访问 | 产品 `724e2e5f`，exact `48799475026`；独立 3,406 检查、0 错误；父五个指定断言失败/一过，候选六过 | 两行 AccessNoTouch 恢复原访问计数合同。A 已将最小语义与共同 oracle 接入 `e2bdf516`，组合 CI 仍由 A 独立验收。没有改低原预期。 |
| EVALSHA 已知身份复用 | 产品 `c390072f → 2afc8dda`，exact `48798156170`；独立 10,163 检查、0 错误；四次实际 exact 通过 | 当前闭合范围为 O0/debug1、完整功能、Embedded Memory RESP2/3。新端到端研究尚未出结果。 |
| 完成态 FCALL host 清理 | 产品 `1f3b0a9b → 2c9fce10`，研究 `48798468926`；独立 27,905 检查、0 错误；240 hot/48 idle 原始窗口 | 预定 500 ms 空闲点内存收益成立，但存在重复热路径成本，不能列为帕累托改进。 |
| 三组补充普通 CI | `48801522264`、`48798155943`、`48799474901`，六个实际任务成功、六个任务 skipped | 原始日志完整保存。Release 实际为 ThinLTO 加 server CGU128 覆盖，不是全默认 CGU1。忽略/零通过的测试进程分别记录，不以总通过数冒充唯一测试数量。 |

### FCALL 清理的内存与速度取舍

16 个继续存活的 library 各完成一次 256 KiB 参数调用，预先指定 500 ms
观察点的配对中位：Embedded RSS/PSS **−11.703%/−12.520%**，TCP server
**−12.309%/−13.118%**，各六组均改善。没有强制 GC、trim 或基线扣除。

同时，Embedded `fcall_calls` 吞吐/CPU-op **−1.568%/+1.593%**，Embedded
`fcall_loop` **−1.289%/+1.308%**，TCP `fcall_loop`
**−1.871%/+2.053%**，三格均六组吞吐差且六组 CPU 差。TCP loop 的两进程
总 CPU-op 仍 **+1.905%**。TCP GET 单对 **−11.930%**、idle AA 单对超过
5% 但预定中位门通过的记录，都原样保留。49/120 个 AB 热窗口不足一万
样本，相关 P99 仅作描述。

完整 Cargo 功能身份、O3/LTO-off/CGU128、Memory/RESP2，以及 ELF 本体未
上传的边界均写入原报告；这些结果不外推 Write/Sync 或 A 的新组合。

## 正在接续的研究

- **reactor 本地 pending 计数**：共同父 `e87a0011` → 生产 `d5d228ee`，生产
  仅 reactor 三处 +10/−1 与 manifest。保留 worker/queue 的 eager 时点。
  专项 `48806086882` 已成功，原产物独立审计进行中；30 格、六平衡对、
  五秒窗口的完整生命周期性能工具在编制。未测候选由 D 保持独立。
- **EVALSHA 端到端研究**：研究头 `cfff886b`，实际运行 `48806421592`。
  固定 20 格，240 AA 全门先于 240 AB，并先执行同 O3 公共 oracle 与
  16 条 Write/Sync 正常恢复流。三个准备版本的源码、工具反例及最终
  24 项 controls/独立审查均已包含，产品结果仍未闭合。
- 原 AtomicBool-ready、旧 lazy 初始化与其它 HOLD 结论继续保留。
  A 负责集成；D 不修改 main 或 #158 的 head。

## 原始数据与恢复

共 **131 个原文件、18,454,436 B**，包括三份原始 ZIP、独立审计器、收据、
全部不利结果、首轮 Clippy 失败原日志、六份普通 CI 原日志的无损 XZ，
以及新研究的准备版本和反例。原始 ZIP 的容器字节没有重写。

为完整保留日志末尾空格和换行，原文件放在一个无损 tar.xz 中，再顺序分成
四段，每段不超过 5 MiB；没有修整原日志以满足源码空白检查。整体
15,865,644 B，SHA256：

`c7926ed7df9db57bc640866ee950638ced203fb8001e5eab9eb5c538c7fbc7e2`

`manifest.json` 列出每段以及每个原文件的长度与 SHA256。验证并恢复：

```sh
python3 verify_archive.py
python3 verify_archive.py --restore /absolute/new/session-d-evidence
```

恢复目标必须不存在；脚本核对所有段和 tar 成员后写入原文件，不会运行产品
或展开 ZIP。随后按各审计器的说明展开对应原 ZIP 并指向冻结 Git 对象，
可重新复算结论。容器中的直接分片提案作为准备历史保留；本目录的
`manifest.json` 与 `verify_archive.py` 是实际交付的恢复入口。

原始运行：
[TTL exact](https://github.com/nazozero/nazo-state/actions/runs/48799475026)、
[EVALSHA exact](https://github.com/nazozero/nazo-state/actions/runs/48798156170)、
[FCALL retention](https://github.com/nazozero/nazo-state/actions/runs/48798468926)。
协作说明见 #158 评论 `7623707744`、`7623844240`、`7624200337`。
