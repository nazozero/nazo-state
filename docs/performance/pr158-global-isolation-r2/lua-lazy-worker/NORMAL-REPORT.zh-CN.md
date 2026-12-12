# Lua Lazy worker R5：正常产物实际摄取与独立复核闭合

## 结论与实际范围

正常构建两臂均完成原始摄取和全文复核：12 个 ELF 正文、每臂 163 条 Cargo artifact、6 个实际 rustc/Cargo producer join、20 个 builder 受控阶段以及10条原 driver 编译命令均通过。源码固定为 c721 上的 R2 两叶189523/bdb9，helper088747，run48974754419。尚未在本机运行这些产品或性能面板，本结论不表示采用 lazy worker 的性能改动。

R3 正确性另在 helpercdef/run48977054490 的175751/2293两叶上实际执行并独立审核：31个正例通过、1个预期原版 cold 资源断言反证、2个 no-Lua build；48个受控阶段47个退出0、1个精确目标101，全部 wait/quiescent。四个该门禁 ELF 正文完整验证。R2→R3只涉及共同 cfg(test) oracle 与 manifest，实际正常产物仍标记R2，不假称R3同tree。

## 本地五次审计阶段及保留的失败

原顺序实际退出为 normal-parent0、normal-native0、normal-audit0、normal-closure-addendum1。第四步从旧 EVALSHA 配方继承的阶段全表包含内置fetch-locked，但实际冻结088747配方的fetch在独立workflow步骤，builder内只有10项。它在精确全表断言失败，没有绕过或自动重试；原63e9索引、reader、stderr和exit1均保留。

主控完整审核最小r2差异后，另一次 normal-closure-addendum-r2 实际退出0、waited/quiescent，无超时、信号或 stderr。只修正明确的10项stage合同、normal索引4、driver切片5及输出身份/计数。所有source/feature/freshness/owner/log/driver断言保持。独立fetch只能声明冻结Git中的完整命令和Actions API的两次step success；没有归档原fetch stdout，不能宣称已独立读取其正文或将其算为inner owned阶段。

## 完整产物与证据保留

parent artifact16617428498：200,759,605 B，ZIP SHA f1ad3abf6d63e1bb220d0bf277e37a4cb43b641813940c8d4a502c67cf4aea94。native artifact16617832217：201,147,658 B，ZIP SHA0674d261409c0caf66f95b7cca008281d39a32d82b67d6b9db03085490d07eeb。开始前fresh API核精确run/helper/size/digest且未expired；每一ZIP member读至EOF校CRC，tar正文与inventory逐项核对，所有six ELF完整SHA和x86_64头通过。

每臂五个大ELF保留完整gzip、小Lua wire-driver保留raw，原始编译日志/manifest/source pins仍在。独立normal audit再次解压流式核验大ELF全文；没有只看文件头或hash标签。可重新下载的transport ZIP只在原摄取程序完整验证后删除，下载收据和body来源不变。摄取最低free分别752,218,112 B与545,492,992 B，均高于原376 MiB规则。未对未归档的transitive rlib正文冒称独立全文核验。

所有实际ELF SHA、存储路径、manifest、source、阶段回执见FINAL-RECEIPT.json和final-index.json。私有签名URL请求文件维持0600且不进入公开索引。

## 下一步

只准备原Lua144计划，保持四表面、四方法、普通KV、同CPU合同、120000ms统一上限和1000批P99门槛，完整计入构造→首次CPU及时间。四个必要raw ELF另需1,220,989,848 B；保留原256 MiB准备余量时free至少1,489,425,304 B，等待主控资源/产品窗口。没有以冷构造减少替代首次总成本，也没有从本次正确性与构建通过推出性能改善。
