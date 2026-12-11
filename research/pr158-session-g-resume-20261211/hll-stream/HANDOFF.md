# 会话G→A：HLL单键计数独立成果

产品：`7ad07880cfc1fae6214840613ccb15e5967c8adf`，tree `aaf5110d10631e5b1c809465c834d5833f45ddb5`，直接父 `3207c15d75d926846fde6d3e368d4de81a4dca3d`。请仅取这一个独立叶子，不取旧e87/ba452或旧G算法整链。

## 已实际完成

自身CI48817469548：correctness150096949718及release150096950514 success，10项HLL共同/差分/持久化测试逐名ok；release仍服务CGU128，不冒称默认CGU1性能。专项研究5826c8c9 / run48820270151 / job150106892809实际success，原artifact16545976003未重归档。

独立首轮27,784断言全部通过，无运行后schema修正。33AA全过、33AB全可判，792测量行+48smoke行；288持久测量行均重开，另12通用TS/TopK/KV durability控制。无越冻结门退化、未决、命令或功能失败。

## 成本删除与语义

单键读取直接借用HYLL表示；cached dense只校固定header/长度并读缓存，cached sparse完整验证全部runs且Keep原字节；miss直接形成64桶直方图及最终规范表示，去掉16,384寄存器中间数组。完整保留错误先后、非规范输入、全部0..63 dense rank、reserved header、包含header的3000边界、cache高位重复Put、TTL/WAL与回调原子性。原decode/encoded/estimate/PFADD/merge等16方法体不改，估计算术顺序不改；不降低精度。

|实际场景|吞吐候选/父|CPU/命令|P99|
|---|---:|---:|---:|
|Native Memory refresh|2.826023|0.354107|0.240995|
|Commands Memory refresh|2.017249|0.495727|0.516563|
|Commands Write refresh|1.683681|0.593940|0.678350|
|TCP Memory refresh|1.159483|0.862423|0.861909|

缓存dense吞吐：Native80.016898×、Commands12.735805×、TCP1.828353×；缓存sparse：Native2.614519×、Commands1.255126×。全部9个refresh格吞吐与CPU方向均改善，Sync由原持久化成本主导；不将不同研究的倍率相乘。

## 不能省略的限制与反面

这是Rust1.100.0、O3/LTOoff/debug0/CGU128、完整core/server功能、同runner六配对、AA1秒/AB3秒合同。P99为完整batch直方图nearest-rank上界；TCP CPU只计server。原artifact没有8份ELF正文，源manifest、实际编译器/链接/ELF hash收据已核，未声称重hash缺失正文。

门内不利方向完整保留：Native Memory KVSET吞吐0.986919、CPU1.013242；Commands Sync KVSET P991.034850；最大PSS Native Sync refresh1.033605。33格完整表和原始比率在README/summary；“无越门退化”不等于所有指标严格零回退。

此叶已满足G的冻结专项门，可由A接入独立组合验收。A仍负责当前架构适配、完整最终组合及默认发布profile；G不修改PR head或自行合并。其他HOLD候选保持隔离。
