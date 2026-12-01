from pathlib import Path
import json,sys
root=Path(sys.argv[1]);d=json.loads((root/"verification.json").read_text())
a,h,c,m=d["archive"],d["hour"],d["cpu"],d["memory"]
p={r["name"]:r for r in d["phase_observations"]}
v=d["roles"]
s=[f"# 固定原生实例的一小时稳定性审计",
   "",
   f"GitHub Actions {a['run']}，原始工件 {a['id']}，ZIP SHA-256 `{a['sha256']}`。工作流提交 `{a['evidence_head']}` 与受测生产提交 `{d['frozen_source']}` 分别固定。实际进程执行独立原生驱动 ELF `{d['actual_driver_elf']}`；驱动以 Rust 1.100.0 和 Edition 2024 构建，只启用冻结核心的内存路径。全程单个 Store、同一进程、两个持久工作线程、各自独占键，另有一个控制线程和一个独立观察进程。",
   "",
   f"**预注册运行条件{'通过' if d['qualified'] else '未通过'}。** 计划 {h['offered']:,} 条普通操作，完成 {h['completed']:,} 条；截止时已完成 {h['before_or_at_cutoff']:,} 条，截止后完成 {h['after_cutoff']:,} 条。包含排空的暴露 {h['seconds']:.6f} s，吞吐 {h['drain_inclusive_ops_s']:,.3f} 条/s。此处是单次、16,000 条/s、64B Arc 值、两个工作线程私有键集的候选 Memory 运行。无法据此评估相同热点键上的竞争、Sync、竞品配对或其他到达率。",
   "",
   "## 样本、计时和资源",
   "",
   "每个工作线程每毫秒自驱动一批八个调用；每五个中有一次替换。60 个窗口按预定 tick 归属，每窗 960,000 个普通操作，其中读取 768,000、替换 192,000。两条时间边界对同一批调用各记一次；不能把两边样本相加当作工作量。每窗及全局的六个角色计数、时间顺序、汇总关系和分位数资格均已检查。全局读取共 46,080,000 次，替换 11,520,000 次。",
   "",
   "| 边界与角色 | 总样本 | 全程 P95（µs） | P99（µs） | P99.9（µs） | 各分钟 P99.9 最小–最大（µs） |",
   "|---|---:|---:|---:|---:|---:|"]
for key,desc in (("all_api","API 全体"),("get_api","API 读"),("replace_api","API 替换"),("all_due","计划至完成 全体"),("get_due","计划至完成 读"),("replace_due","计划至完成 替换")):
 r=v[key];lo,hi=d["per_role_minute_p999_range_ns"][key]
 s.append(f"| {desc} | {r['count']:,} | {r['p95_ns']/1000:,.3f} | {r['p99_ns']/1000:,.3f} | {r['p999_ns']/1000:,.3f} | {lo/1000:,.3f}–{hi/1000:,.3f} |")
s+=["", "原始工件只含各 HDR 的 count 和三个分位点。审计验证读／替换各自的人口、全局与各分钟归并范围、计数守恒及分位数顺序；缺少桶频数或逐请求数据，无法像 W1 那样独立重算分位值。分钟是计划工作窗口，不是实际完成时刻分桶。after_cutoff 用整个小时的统一截止时刻。计时器位于应用封装内，包含完整值核验和替换时的分配与旧值同步释放；生成预期值在计时器外。计划至完成还包含自 pacing、轮到同批后续命令前的等待和维护干扰，未设置独立生成器。", "",
    f"普通操作的分母为 {h['completed']:,}。耗费 {c['timed_process_s']:.6f} s 进程 CPU，即 {c['timed_us_per_ordinary']:.6f} µs/普通操作。该数值包括 200 ms 起跑准备区间、工作线程创建、TTL、sweep、直方图采集和分钟聚合。进程全生命周期为 {c['child_lifetime_s']:.6f} s（{c['lifecycle_us_per_ordinary']:.6f} µs/普通操作），外部观察进程为 {c['observer_s_excluding_final_report']:.6f} s（{c['supervisor_us_per_ordinary']:.6f} µs/普通操作），合计 {c['lifecycle_with_observer_us_per_ordinary']:.6f} µs/普通操作。观察进程的计数止于子进程退出，随后解析和汇总另计。",
    "",f"72,000 次 TTL 插入与期限缩短，延期 {d['maintenance']['ttl_deferred']} 次；定时全分片 sweep 共 {d['maintenance']['sweeps']:,} 次，检查 {d['maintenance']['sweep_examined']:,} 条并删除 {d['maintenance']['sweep_removed']:,} 条。驱动在结束后另做一次清扫。每个 TTL 回合内有读、插入、读回验证和缩短期限；这些均由程序断言并记为回合，未分别纳入普通操作吞吐。",
    "",f"以 workers_ready 为相同墙钟原点，暖期 10–19 分钟共有 {m['warm_count']} 个采样，PSS 中位 {m['warm_median_kib']:g} KiB；后期 50–59 分钟共有 {m['late_count']} 个，中位 {m['late_median_kib']:g} KiB。变化 {m['change_kib']:+g} KiB，允许增长 {m['allowance_kib']:g} KiB。共 {m['sample_n']} 个进程观察点，最大相邻间隔 {m['max_sample_gap_s']:.4f} s；最大实测 PSS {m['max_observed_pss_kib']:,} KiB，内核进程生命周期最大 RSS {m['process_lifetime_maxrss_kib']:,} KiB。瞬间 PSS 峰值、不可见宿主与 CPU 物理独占缺乏独立证据。", "",
    "## 释放", "",
    f"结束时校验 32,768 个普通键的全部 64 字节，以及 64 个已到期的 TTL 键；删除 24,576 个普通键并 shrink 后仍有 8,192 个驻留键。此时对已删除键的 Weak::strong_count 为零，验证用弱引用仍可保留 Arc 的分配。正常 drop 最后一个 Store 后全部 32,768 个弱引用均无法 upgrade；驱动随后释放全部弱引用、版本向量和汇总直方图。", "",
    "| 阶段 | RSS（KiB） | PSS（KiB） | 自 drain 阶段末的进程 CPU（ms） |",
    "|---|---:|---:|---:|"]
for key in ("schedule_drained","oracle_complete","after_remove_and_shrink","after_normal_drop","post_drop_idle"):
 t=p[key];s.append(f"| {key} | {t['rss_KiB']:,} | {t['pss_KiB']:,} | {(t['process_cpu_ns']-p['schedule_drained']['process_cpu_ns'])/1e6:.3f} |")
s+=["","该组记录区分了对象无强所有者、弱引用消失，以及 11 秒后分配器仍保留的进程内存。退出后的 RSS 下降没有充当对象释放证据。该类型的 Arc 所有权检查不能覆盖所有用户自定义 Drop 和 Deserialize。", "",
    "验证器直接读取 ZIP 内的 native.jsonl、process.jsonl、lifecycle.json、构建输入、工具链和特性树。verification.json 汇总哈希、逐项证据和门槛；minutes.csv 保存 60 分钟 × 6 个角色的完整摘录。运行 python3 verify.py ARTIFACT_ZIP GITHUB_INDEX_JSON OUTPUT_DIR 及 python3 write_report.py OUTPUT_DIR 可重建本报告。"]
(root/"REPORT.md").write_text("\n".join(s)+"\n")
