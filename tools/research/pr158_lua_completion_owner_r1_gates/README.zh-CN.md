# Lua completion owner：六项普通正确性门禁

这是独立于 R5/R6 worker 延迟初始化的候选。两产品源同以 e055 为唯一父提交，保留原 work.rs 与原五项测试，追加同一真实 reactor 普通 TCP 用例。生产差分仅 reactor.rs 与完整manifest：首次真实dispatch才创建完成队列，reactor本地accepted-but-unconsumed计数为零时不取锁；失败dispatch不增加计数，所有原完成处理顺序保持。

本 helper 明确使用六项/臂、十二正例、零目标反例、两份no-Lua build-only的新合同。没有冒充R6的16项/臂或31+1结果。复用其原owned组生命周期、O0/CGU256/LTOoff/checks/unwind编译合同、实际Cargo/rustc解析、原输出/压缩完整ELF保留；不执行以前停止的compact异常场景。旧有两个worker测试的预期panic逐字绑定真实source:line:column，其他测试任何Rust panic均拒绝。实际每项libtest的filtered count必须等于当次真实完整inventory减一。

新普通用例使用两个脚本客户端、两轮、21个EVAL回复（17成功+4普通RESP错误），覆盖脚本连接QUIT、完成归零后的新连接复用、普通SET/GET与PING，以及worker/Source自然退役。普通命令在两个脚本线程每轮join后执行；不声称确定与Lua重叠，不保证take.len()>1，不替代活跃公平性/性能测试。R1新增用例的即时Waiters强引用计数竞态已在任何执行前删除；R1源及修正记录保留。

源码review通过不是实际测试通过；gate通过不是性能通过。正常O3下还须实测完整功能未用、首次使用、活跃Lua、TCP与嵌入式对照；嵌入式直接执行未改，不提前声称收益。两源leaf已发布，但本helper不更新PR head、不自动采用生产代码。
