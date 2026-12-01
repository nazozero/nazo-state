# 有界 checkpoint/memory 追加：已执行与独立核对

预注册的12/12个进程完成，全部full-value / 4096 ACK / 1024 live key验证成功。随后只解析回执与原始样本重新核对派生指标，没有重跑负载。复用cold-final的两种prepared snapshot和原ELF；复制、warm和观测均在共享flock内，无Rust或生产修改。

## 三轮内存观察

单位为KiB，数组按rep 0、1、2排列。PSS是采样峰值；VmHWM包含startup和prerequisite open。after_phase明确指checkpoint后。

| Payload | Metric | Serial三轮 | S3三轮 | S3−serial三轮 | 中位差 |
|---|---|---|---|---|---:|
| 64 B | pss_before_phase_kib | 1045, 1041, 1077 | 1085, 1065, 1097 | 40, 24, 20 | 24 |
| 64 B | pss_sampled_peak_kib | 1129, 1125, 1161 | 1249, 1229, 1261 | 120, 104, 100 | 104 |
| 64 B | pss_sampled_peak_minus_before_kib | 84, 84, 84 | 164, 164, 164 | 80, 80, 80 | 80 |
| 64 B | pss_resident_after_phase_kib | 1045, 1041, 1077 | 1165, 1145, 1177 | 120, 104, 100 | 104 |
| 64 B | rss_hwm_before_kib | 1668, 1664, 1704 | 1708, 1688, 1724 | 40, 24, 20 | 24 |
| 64 B | rss_hwm_after_kib | 1672, 1668, 1708 | 1792, 1772, 1808 | 120, 104, 100 | 104 |
| 64 B | rss_hwm_increment_kib | 4, 4, 4 | 84, 84, 84 | 80, 80, 80 | 80 |
| 4096 B | pss_before_phase_kib | 5005, 4989, 5005 | 5017, 5049, 5049 | 12, 60, 44 | 44 |
| 4096 B | pss_sampled_peak_kib | 13225, 13209, 13225 | 13257, 13289, 13289 | 32, 80, 64 | 64 |
| 4096 B | pss_sampled_peak_minus_before_kib | 8220, 8220, 8220 | 8240, 8240, 8240 | 20, 20, 20 | 20 |
| 4096 B | pss_resident_after_phase_kib | 9105, 9089, 9105 | 9137, 9169, 9169 | 32, 80, 64 | 64 |
| 4096 B | rss_hwm_before_kib | 9704, 9556, 9700 | 9608, 9632, 9632 | -96, 76, -68 | -68 |
| 4096 B | rss_hwm_after_kib | 13796, 13804, 13796 | 13744, 13768, 13768 | -52, -36, -28 | -36 |
| 4096 B | rss_hwm_increment_kib | 4092, 4248, 4096 | 4136, 4136, 4136 | 44, -112, 40 | 40 |

## 可支持的结论与静态边界

- 4 KiB输入：S3−serial的采样PSS峰值为+32、+80、+64 KiB，中位+64 KiB；各进程peak−before为serial 8220 KiB、S3 8240 KiB。此次三轮采样未显示相对baseline再增加约4 MiB的阶段峰值。
- 64 B输入：peak−before为serial 84 KiB、S3 164 KiB；S3−serial的绝对采样峰值差为+120、+104、+100 KiB。
- **完整control snapshot副本在源码中确实存在。** `durable.rs:307–327`保留live values和原snapshot编码，`parallel_journal.rs:223–224,245–252`再分配40+payload.len()并复制整份编码。4 KiB×1024 keys的额外buffer约4 MiB加元数据。这一对象复制事实，与两版本过程峰值之差不等价。
- 过程峰值不能反证复制不存在；共同编码阶段、分配器行为、复用与采样均可能影响观察。本次没有对子阶段做分配归因，不把其中任何机制当作已证实原因。
- 最大实际采样间隔约3.096 ms，不能排除更短的未采到峰值。VmHWM after−before只反映超过既往高水位的量，不是checkpoint独占内存。
- memory-pass wall time仅作采样干扰诊断，不替代原144过程无sampler的checkpoint time；本追加不用于热路径获胜或内存安全上界证明。

## 数据与来源

- 12个新进程、152条原始RSS/PSS样本，最大实际间隔3.096025 ms。
- ready/done均为checkpoint；派生after_phase字段与helper历史after_open字段逐项核对，保留所有原始样本。
- 机器计划checkpoint-memory-plan.json先于首个进程保存；人类可读预注册为research/parallel-cold/CHECKPOINT_MEMORY_PLAN.md。
- 计划SHA-256 `030f9498c37a50d8279aa42424bb1aeee1414c5d65400a233bc380da2b405f58`。
- observations SHA-256 `dfd6db15116328ca71be012633769dd99cfc4b05cae6238f26aa52d454c6234c`；summary SHA-256 `452ae3f0e52834ca0ebf38c7e03c7aa7b4d554b3e6b9597da0dd080875344093`。
- results/checkpoint-memory/保留12份receipt、全部样本、summary和independent-audit.json；归档仅需metadata，不加入数据库镜像。
