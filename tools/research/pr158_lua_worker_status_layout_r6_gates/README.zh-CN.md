# Lua R6 状态布局：真实 R3 门禁复用

本 helper 只为未采用的 R6 表示实验生成实际正确性证据。eager common 175751 保持原 c721 sole parent；candidate 7c929 真实 sole parent 是 R5 2293，tree b5dcdedf。来源检查逐臂绑定真实 sole_parent，不将 R6 写成 c721 直接子提交。

完整执行、解析、16 个共同 oracle、每臂所有 owner/超时、31 正例＋1 精确冷态反证、两份 no-Lua build-only 合同全部继承实际成功的 R3 helper cdef32。唯一非身份运行源码变化是 contract.py 对逐臂真实 parent 的检查及40位格式校验。WorkerState 新增行使既有 work.rs 内同一测试 panic 从336移至356，column41、message、类型及其他所有匹配字段不变；没有放宽异常匹配。共同测试正文完全相同，冷态断言仍667:5。新增 pause.rs 正文绑定也接受原格式检查。

R5 原144格正常结果以及较早 R1/R2门禁失败继续保留，不能由本轮通过抵销。这里无正常O3或性能结论，也未运行此前停止的compact异常复现。gate成功后仍需全功能正常产物、完整首次使用与热态成本，以及普通KV无回退的实际反证。

源树通过原完整manifest检查；helper source identities由 helper-pins/product-pins绑定。原R3执行源码可在cdef32树的tools/research/pr158_lua_worker_lazy_r5_gates中逐字复核。R6两生产路径增量与独立源码审查随包保留。
