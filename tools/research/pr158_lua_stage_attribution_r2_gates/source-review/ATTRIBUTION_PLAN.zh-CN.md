# Lua 自身成本：独立阶段归因源码计划

## 当前证据与目的

固定源码 efc426a2f78de50981b067a648032b088471257d，生产与 c721 相同；不叠 lazy worker、Arc、completion、callback-cell 或 EVALSHA-name 候选。已有正常 O3 EVAL/EVALSHA 与 FCALL 聚合 CPU 只能指出研究优先级，不能把二者差额直接归因为 VM 初始化或编译。本包目前只有源码与计划，0 原生编译、0 产品执行、0 实际阶段读数。

目标是对真实路径计量：fresh VM+stdlib、服务环境/API 工厂、protected bootstrap 的文本/portable-bytecode 分支、用户编译、invoke、Rust/Redis callback、RESP 编码及实际 owner 析构。研究插桩与最终无插桩 O3 验收严格区分，不把诊断数据称为正常性能收益。

## 真实路径与 exclusive 账目

三个入口只包围实际外层执行片段：script::run（嵌入式/原子事务入口）、staged_library（函数准备/目录操作）、eval_staged（TCP实际执行，含已准备 FCALL）。同线程嵌套入口只记录一次 outer root。当前 staged_library 唯一生产调用者在 transaction/scope.rs 同线程同步将 Prepared 移交 eval_staged，这仍是两个独立入口记录；不能声称一条 RESP 命令必然等于一条记录，也不宣称当前在这两入口之间发生线程切换。普通 KV 在 invoked 检查前返回，不进入观察器。

Root 下保留 Prepare/VmCreate/Invoke 等嵌套归因。VmCreate 内包含 RuntimeBootstrap→NewState/StdlibOpen，以及 PolicyAndWrapper、BaseApi、DataLibraries、ProtectedEnvironment。protected 分为文本 compile/dump/eval、缓存 bytecode eval 与 factory；不把用户源码解析和环境工厂混为一项。UserCompile 是真实 Vm::compile 的完整区域，含 load source/环境设置和编译；还没有宣称仅 parser CPU。Invoke 含参数准备、调用、回调及回复编码。FunctionCall→CaptureSetup/VmExecute；RustCallback 内细分 RedisArguments/RedisDispatch/RedisReply。ScopeInvalidate 只计 invalidate_all 函数体，不能当整个 scope 析构。

PreparedOwnerDrop 用保留原词法归属点的临时 Tracked 包装实际 drop(value)，覆盖字段析构；SCRIPT LOAD/compile失效的临时 VM 另计 TemporaryVmDrop。成功编译后通过 into_inner 将原 owner 原样移回 Prepared。FCALL 的 Prepared 析构可能只是 Arc 释放，存活函数 catalog VM 不因此销毁；目录 FLUSH/服务 teardown 不得伪装成每次 FCALL 的 VM drop。

每段同一执行线程读 Instant wall 与 CLOCK_THREAD_CPUTIME_ID，64层固定栈记录 child inclusive 后从父段扣除，得到 exclusive。每条有效记录必须满足所有 phase exclusive 总和精确等于 root inclusive（两个时钟各自验证）。重入同名阶段可以多次出现，inclusive 互相重叠而 exclusive 不重记。CPU 时钟失败/深度溢出/不匹配退栈使记录 invalid，不回退到 process CPU，也不把负值截断成可接受值。

额外计数只统计真实已执行的 register map hit、miss扫描、实际扫描元素、append/非dedup append，以及 Rust trampoline scan/元素和 callback 创建。计数按当前最内层 phase 归属；不消除扫描、不改变 registry index、不声称元素次数等于 CPU。

## 插桩边界与开销

只在显式 --cfg nazo_research_lua_stages 编译本研究模块；不增Cargo依赖、feature或新线程。运行时 window off/cold/warm，warm 跳过每线程前1024个外层入口片段，最多64条；仅真正Lua入口首次初始化线程文件/观察状态。固定TLS数组、少量RAII guard与当前线程clock会改变诊断构建的执行布局/开销，off仍保留已编译的入口/TLS检查，因此off也不能当原无插桩正常构建。

输出在 root计时结束且释放Collector借用后写独立PID/TID CSV。I行只记录文件/header初始化，不等于全部构造或全部观察器成本；W行记录写trace成本且不含W自身写入。每条记录及所有partial窗口均保留。warm目录操作线程可能只有header、没有达到1024条选中阈值，reader显式保留这类零采样文件，同时要求每个给定真实Lua PID至少一个完整64条窗口。

read_trace.py 独立硬编码schema/phase/counter，验证完整结束、序号、所有者PID、字段/计数、精确exclusive守恒；不会读取活跃/proc或非owned进程。PID集合必须来自原runner的实际回执，reader不自造所有权证明。校准example使用完全相同collector/线程clock，只计64条空/嵌套段，公开读取开销的尺度；不自动从产品段减一个常数，也不从64条诊断样本声称P99。

## 可执行的下一阶段顺序（尚未执行）

先用原六个正常语义目标同时检查原源与诊断源：lua_runtime 的前三个现有正常测试，以及protocol/lua_bootstrap的三个原目标；正文逐字不变。诊断源另运行tests/research_lua_stages.rs两个正常生命周期目标，覆盖嵌套exclusive守恒与public LuaRuntime真实创建→compile→call42→drop。不启用excluded VM/runtime crate已有损坏libtest目标，也不恢复被停止的异常复现。具体cargo inventory/实际test count仍须由受控编译记录证明。

随后分别构建U（原efc无插桩）、D（相同O3/ThinLTO/debug1/CGU1与完整默认能力，额外明确研究cfg）。D builder/manifest必须标成diagnostic并独立校验真实flags，不允许塞进现有normal无额外flags的验收身份。原Rust driver/fixture/run.py量测正文保持。测试分别执行U、D-off以量化插桩布局/禁用路径扰动，再用同一D ELF执行cold和warm；不能把D结果与正常baseline混表作采纳依据。

首批以原Commands和TCP的EVAL/EVALSHA/FCALL六个read/Memory/P16 case作归因，每次仍沿原main、同CPU合同、资格门槛和严格reply/state校验。环境变量只选择诊断window与owned输出目录，不替换工作负载生成器。正常最终候选验收仍覆盖完整144及原普通路径面板；诊断case子集不能支撑全局性能采用。根须先审本源、发布明确U/D叶/flags helper，并调度单独编译/产品窗口。

## 可证伪决策

若StdlibOpen或BaseApi的exclusive CPU并不占主要份额，即使注册扫描很多，也不先重写注册器。若ProtectedBytecodeEval/Factory占主导，则比较portable字节解码、fresh环境构建各自份额，保留freshVM、debug源名、globals/RNG/GC/budget/flush语义，不共享可变GC句柄。若UserCompile占主导，再研究可携带完整调试信息和64MiB记账的不可变编译产物；不将原SHA小补丁负结果抹去。若drop或callback/RESP占主导，则各自沿实际owner/回调范围设计独立改动。后续允许结构重写，但每个候选先语义，再同等正常O3全链路，收益不足或负格可复现即保留不采用。
