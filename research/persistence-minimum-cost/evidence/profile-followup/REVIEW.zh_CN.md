# 独立 CPU 采样复核

**本次取得有效的少量用户态样本；C4 原先的三份零样本记录继续保留。**
这是一项独立诊断，不加入正式 75 次主矩阵或 8 次生命周期矩阵。
没有在本地追加实验，也没有进行第三次采样尝试。

## 来源与源码边界

- [独立 CI 46289607711](https://github.com/nazozero/nazo-state/actions/runs/46289607711)，
  固定源 `e8676080c37230c159f8a04925826ec27417c676`。
- artifact `15320554121`，ZIP 17,124 B，24 个原始文件。下载后独立重算 SHA-256 为
  `d5a8c981f43cfe996f2dd1006a93386eb990fa74a99d1b1fd39f41083a0c7532`，
  与 GitHub artifact digest 一致；ZIP CRC、成员路径及解压文件字节均通过检查。
- 收据中的 22 个源码摘要全部与该固定 Git 提交吻合。生产源码、冻结基线、benchmark、
  RESP/资源辅助代码、Cargo 配置和工具链与正式测量源
  `64edb1cb2b4b1203873b284272819c745368bd77` 的 Git diff 为空。
  `profile.sh` 的变化是识别本次 perf 的权限错误措辞，进入原已存在的可选 sudo 分支。
- 新旧 CI 收据与 profile 元数据均记录 ELF
  `e65e1ac7360da122f5df0dd6cf90ec7e626e407728db7c7f861ded52d157f523`。
  artifact 未包含可执行文件本体，因此这里核验的是收据一致性，不声称独立重算了 ELF。

24 个原始文本/JSON 文件逐字保存在本目录；[download.json](download.json)、
[receipt.json](receipt.json) 及 [provenance.json](provenance.json) 保留下载摘要、来源和复核证据。
已核验的 ZIP 不在仓库重复存放，临时连接器文件引用不纳入公开收据。
本次使用独立 Azure runner，收据记录 4 个逻辑 CPU、AMD EPYC 9V45。
原 [C4 失败诊断](../formal/DIAGNOSTICS.zh_CN.md) 没有被覆盖。

## 实际取得的样本

三项均使用 `cpu-clock:u`、999 Hz、平面采样；配置为 `write`、4 workers、256 个键、
每值 4,096 B、20,000 次操作及 256 次 warmup。第一次普通用户尝试的拒绝文本均保留在
`*.user-rejection.txt`；随后使用已有权限的 sudo 分支成功采样，未修改内核策略。
汇总见 [profiles/status.json](profiles/status.json)，逐项结果见下表。

| 引擎 | status | record / decode / report | 实际 samples | 报告的 lost samples | 重开前 / 后核验键数 |
|---|---|---|---:|---:|---:|
| baseline | sampled | 0 / 0 / 0 | 181 | 0 | 256 / 256 |
| candidate | sampled | 0 / 0 / 0 | 202 | 0 | 256 / 256 |
| Kevy | sampled | 0 / 0 / 0 | 88 | 0 | 256 / 256 |

重开前的 `all_payload_bytes`、`cardinality_checked` 均为 true。
profile JSON 在重开后只保留 `recovered_keys=256`，没有重复保留两项布尔字段。
固定 benchmark 源码确认这个数量仅在同一 `verify()` 完成全部键、全部字节和准确基数
检查后返回；失败会使工作负载以非零状态退出。本次三个 `record_exit=0` 及恢复数量
因此支持该核验路径已通过。完整 benchmark JSON 未保留，不能再逐字段复算其测量指标。

## 最高采样符号

下表百分比直接取自 perf 的排他用户态 sample-period overhead，括号为样本数。
它们覆盖初始化、warmup、测量、验证和恢复整个命令，不是稳定写入阶段的专属占比。

| 引擎 | 第一项 | 第二项 |
|---|---|---|
| baseline | Postcard `Vec<u8>` 序列化字段：36.46%（66/181） | Postcard `Vec<u8>` 序列反序列化：21.55%（39/181） |
| candidate | 同一序列化符号：31.19%（63/202） | 同一反序列化符号：23.76%（48/202） |
| Kevy | `kevy_sys::checksum::crc32c_x86`：18.18%（16/88） | `kevy_store::Store::set_value`：10.23%（9/88） |

原始完整符号名与可见行见
[baseline 报告](profiles/baseline-4096.report.txt)、
[candidate 报告](profiles/candidate-4096.report.txt)、
[Kevy 报告](profiles/kevy-4096.report.txt)；机器可读解析也保存在
[provenance.json](provenance.json)。报告样本总数与 JSON 的解码计数一致，逐行百分比与
样本数之比在两位小数舍入范围内一致。

这些观察支持继续检查 Nazo 的字节值序列化与恢复路径。由于两版 codec 未变、采样数少且
包含恢复，不能把 36.46% 到 31.19% 的占比变化解释为序列化优化收益，不能把反序列化
占比归入日常写操作，也不能由 Kevy 的不同热点推断其持久化保证等价或性能优越。

## 保留的限制与警告

1. **每引擎仅一次诊断，181、202、88 个样本。** 单个样本已占约 0.55%、0.50%、1.14%。
   这只能用于寻找检查方向，不能判断性能回归或统计显著性。
2. **三份 report.stderr 均有 `Invalid HEADER_EVENT_DESC` 警告。** report 仍以 0 退出并解出
   与事件计数一致的符号表，decode.stderr 为空；但报告的 first/last sample 与 duration
   元数据均为零，不能拿这些栏位推导采样时长或 CPU 时间。
3. 报告使用 0.5% 显示门槛和 100 行上限。本次三份均不足 100 行；候选表列出 178/202
   个样本，其余 24 个样本未列入可见符号表，符合单个样本低于门槛的情况。
   这不等于发生了 24 个样本丢失，报告的 lost samples 为 0。
4. 采样只覆盖用户态 on-CPU，不记录内核执行、调用栈或离开 CPU 等待同步的时间。
   用户态 `syscall` 符号也不能用来估计 fsync 等待；任何热点百分比都不是总 wall time 占比。
5. 既有脚本仅保留有限文本及 JSON，已删除原始 perf.data 和逐样本流。本次复核范围是
   保留下来的计数、符号报告、命令、stderr 与固定源码，无法重新符号化或重新解码原始数据。
   本次采样时的性能数据不补入主矩阵，也不用于替代完整路径的 CPU、吞吐或尾延迟测量。
