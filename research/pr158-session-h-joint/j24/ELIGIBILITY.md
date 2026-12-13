# 首次故障后保留同一计时源

2026-12-13 08:24 UTC，pu5。首个全链路计时窗口前加入 stable。coarse 的业务测试和原时钟交错通过，但将实际库链接至 [edge.rs](edge.rs)，在前后单调、近秒边界、粗时钟中间一次读失败的合成场景中，第一条 OBJECT IDLETIME 对应的 idle_seconds 返回 16,777,215。该反例足以拒绝 coarse 原样用于淘汰。两机未观察到真实 OS 的同类失败，不据此估计发生率。

stable 仅在 Linux 边界使用同一单调时域，第一次不能取粗时钟后保留 CLOCK_MONOTONIC。精细单调时钟是原有 Instant::now 的平台前提。保留粗时钟的分辨率与可能影响 LFU/LRU 排序的秒边界，在真实 ELF 检查同键顺序、响应、TTL、无触碰和 LFU。保留原先的原子重试及 24 位回绕控制。普通命令不得少处理一次真实访问。四臂继续固定 anchor/self/coarse/stable，coarse 只作受控反例，stable 才有进一步考虑的资格。即便有提升，适用平台与精度也须另行评估。
