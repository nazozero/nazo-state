# TS R6 普通路径：已有正常机器码的有界比较

## 结论与当前状态

这次只解释已捕获的 c776/ec86 正常 full-feature control-commands ELF 中的局部代码。结果支持对共用 metadata resolver 的递归关系做独立反证候选；它没有证明原 Commands SET P99 回退的原因，也不支持采用整项 TS 改动。原 378 格中 SET 的 P99 对 p0/p1 三块均更差，中位 +13.40% / +16.28%，继续是采用约束。

两次实际捕获已关闭：parent 24 个工具阶段、native 25 个工具阶段均 exit 0/waited；21 / 22 个函数覆盖 151,488 / 151,550 字节 text。现在所有被物化的 ELF 和四个下载 ZIP 已按独立回收回执退役；这份分析只读取保留的 nm/objdump stdout，不恢复缓存，不调用 binutils，不执行产品或编译。原捕获的 inode/page-cache 不等于原性能窗口 inode/page-cache；正文 SHA 相等只证明代码身份。

## 代码身份与覆盖

| 项目 | parent | native |
|---|---|---|
| 产品提交 | c776ac89d4a645539c3fa47358a83733aeb9d73c | ec86cb65ba8d9733c42106495a9ace0e43ab317e |
| control-commands 正文大小 | 254,535,472 B | 254,818,816 B |
| 正文 SHA256 | 891b42689a2e7f52e36d93f2356f7e7cf5f4b99844ae585fc49123abd5fb8df0 | 3eb77a1556cdb425fa2441baf976a80b5a099319b9bbe55218ead3a96310db4c |
| normal producer | 0030ed83d44f147963fa3fa2c663ad7f94fbe662 | 同左 |

两臂都使用原 full 默认功能、O3、CGU1、ThinLTO、debug1。原普通性能产物与后续同源正常产物的 control-commands 全文相同，由既有 recovery proof 绑定；这不把后续构建当成另一次性能测量。

21 对同名函数中，20 对大小相同；明确遮蔽地址后，19 对指令形状相同。21 对的命名直接调用目标多重集相同。指令形状只遮蔽 RIP 位移/其注释，并把函数内分支改为精确相对偏移、函数外直接分支保留完整符号。寄存器、普通立即数、指令顺序、结构偏移不遮蔽。没有读取 GOT/数据目标，所以 RIP 间接调用与数据引用仍是不透明边界；不能把“形状相同”说成全部机器码、所有调用目标或周期相同。

| 关键函数 | parent / native 字节 | 指令形状比较 |
|---|---:|---|
| metadata::find | 539 / 539 | 遮蔽地址后相同 |
| metadata::child | 952 / 952 | 遮蔽地址后相同 |
| metadata::resolve | 207 / 223 | 不同，细节如下 |
| Memory engine::execute_inner | 11,931 / 11,931 | 遮蔽地址后相同 |
| Memory embedded::dispatch_inner 的 closure#4 | 6,423 / 6,423 | 遮蔽地址后相同 |
| Write / Sync engine::execute_inner | 各 11,954 / 11,954 | 遮蔽地址后相同 |
| Staged<AtomicRows> engine::execute_inner | 30,921 / 30,921 | 错误/清理块布局与相应跳转不同 |
| native 新增 metadata::unregistered | 无 / 46 | 冷函数实际调用 resolve |

Staged<AtomicRows> 差异位于错误分支/清理块顺序及指向这些块的跳转；本次没有执行它，也没有把它解释为直接 GET/3 参数 SET 的计时负项。完整逐函数 CSV 与直接调用多重集保留，不只列有利项。

## 普通命中路径的实际差别

对有效非空 Args、参数数目为 2 或 3、命中注册命令、family=false 的静态路径，resolve 两臂都是 34 条指令、一次直接 find 调用、40 B 栈占用（不含返回地址）。这是逐条静态走读，不是运行中的 retired-instruction 测量。

parent 保存 r15/r14/r12/rbx，再 push rax 作栈占位；返回时 add rsp,8 后恢复四个寄存器。native 保存 r15/r14/r13/r12/rbx，保留原 Args 指针供 miss 的尾跳转使用；返回时恢复五个寄存器。于是普通命中也受到了 miss 分支的寄存器存活关系影响，但既未多出调用，也未增大这一级栈帧。+16 B 函数体和多一次 pop 都不能独立解释 +13% 至 +16% 的 P99。

native 的 unregistered 有一个真实 call 回到 resolve；源码与已捕获的反汇编共同证明这个调用环存在。普通 registered 命中不会执行它。去掉这条递归边，只能作为一个可能让编译器重新处理 inline/寄存器范围的反证实验，尚无收益结论。

## 原命中路径排除项

源码已经证明普通 Embedded command/request 的 GET 与 3 参数 SET 走 execute_version → execute_inner 的直接路径；不会进入 Session::transaction、TimeseriesLocal 的 Keys 分支或 Deadline::enter。实际上并不存在被怀疑的 Deadline::enter(None) 普通入口。连接在原测量循环外创建且复用，也不能把事务 Key 析构体积按每条直接 SET 收费。

本次选取器漏掉了 demangle 后以尖括号开头的若干 impl 方法。已存 nm 里能找到 EmbeddedConnection::{command,request,execute}、Session::pause_classification 和 Probe::finish，但它们的指令正文没有被捕获。execute 符号大小是 26,310 → 26,284 B；仅凭大小不说明更快或内联情况。这个缺口已明确保留；不会为了补它重取已退 ZIP，也不把“未捕获”写成“没有独立函数”。

## 消费端更正与原证据

初版分析把每个 `#` 都视为注释，因此错误截断 Rust 符号中的 `{closure#0}`，使部分函数内跳转无法归一，过度报告“形状不同”。初版完整目录保留为未接受的消费结果。r2 仅按空白包围的 objdump 注释分隔，重新逐原 stdout 校验 SHA、完整指令字节连续覆盖和原工具 exit/wait，实际 Python exit 0。没有修改产品、源叶、捕获 stdout 或原性能结果。metadata 的 207/223、34/34、40/40 结论不受该解析错误影响。

可复算命令是 `taskset -c 8 python3 analyze.py`；输出必须放 fresh 同结构目录，因为脚本拒绝覆盖已有结果。源码、输入 pins、实际执行回执、完整 CSV、普通命中 trace 与 metadata diff 一并冻结。历史可用性见 `ts-r6-asm-and-zip-cache-retirement/retirement.json`；远端 artifact 未过期仅是回收当时的实际检查，不是永久可用承诺。
