# 24 行显式容量 API：F 固定新头的上下文核对

**结论：原 `explicit-capacity.patch` 可以不作适配地干净应用到下列 F 提交；只新增两个维护方法及其文档，现有两个生产文件的其他内容逐字节保留。** 本次没有编译、运行测试或性能测量。

## 固定身份

- F repository：`/workspace/scratch/15124f6f5496/nazo-state`。
- 读取到的固定 HEAD：`9e9b16ff332ddf2f3f1a992a30137ff608fb881c`。
- 该提交 tree：`a45776cc3010d16716fae5b1ce81a654942df161`。
- 补丁：[explicit-capacity.patch](../adoption/explicit-capacity.patch)，SHA-256 `b15376261acf1ecc4a55749b1b2f7b82016552d217c6a26f198eaac75fd5b71b`。
- 独立临时目录：`/tmp/nazo-q8-f-context-sycsasc7`。

只用 `git show <固定 HEAD>:src/store.rs` 和对应的 `src/durable.rs` 读取提交对象，未复制或评估 F 的未提交工作树内容。两个原文件、应用后文件的 SHA-256、Git blob ID、命令结果及范围声明均在 [F_CURRENT_CONTEXT.json](F_CURRENT_CONTEXT.json)。读取结束时 F HEAD 仍为上述提交。

## 核对方法与结果

在临时目录执行 `git apply --check explicit-capacity.patch`，随后执行实际 `git apply explicit-capacity.patch`，两者退出码均为 0，stdout/stderr 均为空。没有修改补丁或增加适配策略。

| 文件 | 新增 | 删除 | 实际变化 |
|---|---:|---:|---|
| `src/store.rs` | 13 行 | 0 | `Store::shrink_to_fit` 及调用合同文档 |
| `src/durable.rs` | 11 行 | 0 | `DurableStore::shrink_to_fit` 及调用合同文档 |

进一步识别并移除应用后文件中的两个完整新增方法块（包含文档与相邻新增空行），结果与各自应用前文件**字节完全相同**。因此本结论不只是“hunk 能找到位置”：F 的普通 read/write、sweep、所有既有事务和并发相关代码都没有被替换或改写；没有混入退休 `filter_map`。

相对 F7，这个 F 新头的 `transact` 已复用可变的暂存 `Change` 数组保存旧值，删除退休 Vec 延迟到真实删除时申请，仍保留既有 bucket-index 失效处理，且 `drop(locked)` 先于 `drop(changes)` / `drop(retired_records)`。这些代码在应用 API 补丁前后全部逐字节相同。这里只确认它们被保留，不对其正确性或性能作新的认证。

## 必须保留的边界

本核对只适用于上述固定 HEAD/tree，不自动覆盖 F 的后续提交或未提交修改。没有写入 F 工作树、改变其 HEAD，也没有改变 Q8 的冻结源码、ELF 或控制器。核对结束时 Q8 HEAD 仍为 `77c844da8009131f89fba02628f563c28c0d0503`，七个冻结编译输入仍匹配 [BUILD.json](BUILD.json)。

[API-only CI](API_ONLY_CI.json) 验证的是固定 F7 加 24 行 API；本次新头的 hunk/字节检查不能冒充针对 F 当前提交新跑过的测试。组合 Q8 ELF 的计时/census 身份同样不转移到这个新的 F+API 源码副本。最终完整容量取舍、普通路径负结果与 F 的整合决定仍应分别陈述。
