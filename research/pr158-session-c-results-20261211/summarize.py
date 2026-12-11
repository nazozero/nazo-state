#!/usr/bin/env python3
"""Recompute the first C study from its three original, unchanged ZIP archives."""
import hashlib
import json
from pathlib import Path
import statistics
import zipfile

HERE = Path(__file__).resolve().parent
ARTIFACTS = {
    'header': (16516155684, 149924036979, 'e76f153ef7727164630f926b3dbd4eb41f3c081d524e2aa3992ebf653c96787f'),
    'tracking': (16515586486, 149924037368, '4062f8a74072e56bf5f4242df40fb5a501973a517553db22640081fdb9b001a0'),
    'array': (16516150933, 149924037491, '322187e2a568e946858daeeeae776c9af62755d91f3c41984f61f08e8a941e64'),
}
METRICS = ('commands_per_second', 'cpu_ns', 'client_cpu_ns_per_command',
           'total_cpu_ns_per_command', 'p99_us', 'rss_kib', 'pss_kib')
BOUNDS = {m: (.85, 1.15) if m == 'p99_us' else (.95, 1.05) for m in METRICS[:5]}


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    report = {'run': 48767846324, 'published_source': 'a5f2d4a4d112bab4f4f2f9bc4e7e3f97eb2e1a19',
              'baseline': '3207c15d75d926846fde6d3e368d4de81a4dca3d',
              'statistics': 'median of within-pair candidate/baseline ratios; no AA adjustment',
              'adoption': {'header': 'hold', 'tracking': 'targeted_repeat_required',
                           'array': 'targeted_repeat_required'}, 'studies': {}}
    lines = ['# 会话 C：首轮完整 TCP/RESP 配对结果', '',
             '三项均完成了实际构建、完整功能 TCP 正确性、所有预声明 A/A 与 A/B。'
             '当前结论是保留 header，继续定向复验 tracking 与 array；没有将局部改善宣布为整体帕累托改进。', '',
             '执行来源：[a5f2d4a4](https://github.com/nazozero/nazo-state/commit/a5f2d4a4d112bab4f4f2f9bc4e7e3f97eb2e1a19)，'
             '[run48767846324](https://github.com/nazozero/nazo-state/actions/runs/48767846324)。'
             '共同性能父版固定为 `3207c15d`，没有追随更新中的 PR head 换基线。', '',
             '## 执行与计量合同', '',
             '- 每 job 在同一路径分别构建精确父/候选，Rust 1.100.0、完整默认服务及实际 core feature union，O3/LTO-off/debug0/全部包 CGU128。不是默认 ThinLTO 发布性能。',
             '- 三个独立 VM 均为 4 logical / 2 physical CPU；server `[0]`、client `[2]`。TCP4 的四个客户端共享一个 client CPU。由冻结源码与 affinity 可推得单 reactor，首轮没有保存逐样本 TID。',
             '- 每 job 两版各通过 network 101 和 tracking 45 项真实 TCP 检查；三个 wire 定向测试各实际运行一项。跨 job 的重复执行不算新增独立测试。',
             '- 每格同 ELF A/A 4 对、A/B 6 对，配对首角色分别 ABBA / ABBAAB；每个客户端至少 1 秒、1,000 批次。三 job 共 720 行正式测量，smoke 不计入。',
             '- 吞吐按命令数；MGET 不乘键数。P99 是完整批次往返的闭环延迟，TCP4 汇总原始直方图，同时保留逐客户端数据。',
             '- CPU 分列 server、所有 Rust clients 与二者合计，不是全系统 CPU。原 server CPU 与 TCP4 墙钟端点未持久化；可核记录值与恒等式，不能声称从缺失原始端点重新测量。',
             '- A/A 中位门：吞吐/CPU ±5%、P99 ±15%。门通过仅表示可审阅；仍检查每对范围、方向和所有代价，不自动采用、不扣除 A/A 偏差、不跨 VM 混池。',
             '- Write/Sync 都验证 ACK 后 SIGKILL/reopen 的最终状态；这不是断电证明。单 reactor 下没有证明跨 worker SyncGroup 合批收益。', '',
             '## 全部场景', '',
             '表中百分比是逐对比值的中位数减一；吞吐正值有利，CPU/P99/PSS 负值有利。PSS 是服务端驻留贡献，不能由暂存分配次数代替。', '']
    for study, (artifact, job, expected) in ARTIFACTS.items():
        archive = HERE / (study + '-original.zip')
        assert digest(archive) == expected
        with zipfile.ZipFile(archive) as z:
            read = lambda name: json.loads(z.read(name))
            result = read('result.json')
            assert not result['independent_failures']
            stages = {kind: read('configs/all-cases-' + kind + '.json') for kind in ('aa', 'ab')}
            raw = {kind: [json.loads(line) for line in z.read('runs/all-cases-' + kind + '/runs.jsonl').splitlines()]
                   for kind in ('aa', 'ab')}
            summaries = {kind: read('runs/all-cases-' + kind + '/paired-summary.json') for kind in ('aa', 'ab')}
            cases = []
            for case in stages['ab']['cases']:
                item = {'case': case, 'panels': {}}
                for kind in ('aa', 'ab'):
                    roles = list(stages[kind]['roles'])
                    pairs = []
                    for pair in range(len(stages[kind]['first_roles'])):
                        rows = [row for row in raw[kind] if row['case']['label'] == case['label'] and row['pair'] == pair]
                        assert len(rows) == 2 and {row['role'] for row in rows} == set(roles)
                        by_role = {row['role']: row for row in rows}
                        ratios = {m: by_role[roles[1]][m] / by_role[roles[0]][m] for m in METRICS}
                        pairs.append({'pair': pair, 'order': [row['role'] for row in rows], 'ratios': ratios,
                                      'quality': all(row['reporting_gates_passed'] for row in rows)})
                    medians = {m: statistics.median(p['ratios'][m] for p in pairs) for m in METRICS}
                    original = next(c for c in summaries[kind]['cases'] if c['label'] == case['label'])
                    assert all(medians[m] == original['median_ratios'][m] for m in METRICS)
                    positive = {m: sum(p['ratios'][m] > 1 if m == 'commands_per_second' else p['ratios'][m] < 1
                                       for p in pairs) for m in METRICS}
                    absolute = {role: {m: statistics.median(row[m] for row in raw[kind]
                                          if row['case']['label'] == case['label'] and row['role'] == role)
                                      for m in METRICS} for role in roles}
                    item['panels'][kind] = {'pairs': pairs, 'median_ratios': medians,
                                           'absolute_role_medians': absolute, 'favorable_pairs': positive,
                                           'quality': all(p['quality'] for p in pairs)}
                aa = item['panels']['aa']
                item['aa_failures'] = {m: aa['median_ratios'][m] for m, (lo, hi) in BOUNDS.items()
                                       if not lo <= aa['median_ratios'][m] <= hi}
                item['eligible_for_review'] = not item['aa_failures'] and all(p['quality'] for p in item['panels'].values())
                cases.append(item)
            report['studies'][study] = {'artifact_id': artifact, 'job_id': job, 'archive_sha256': expected,
                'archive_bytes': archive.stat().st_size, 'status': result['status'], 'resources': result['resources'],
                'started': result['started'], 'finished': result['finished'],
                'row_counts': {k: len(v) for k, v in raw.items()}, 'cases': cases}
        lines += ['### ' + study, '', f"原状态 `{result['status']}`；{sum(c['eligible_for_review'] for c in cases)}/{len(cases)} 格可审阅。",
                  '', '| 场景 | A/A | 吞吐 | Server CPU | 合计 CPU | 批次 P99 | Server PSS | 吞吐有利配对 |',
                  '| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |']
        for c in cases:
            ab = c['panels']['ab']; m = ab['median_ratios']
            fmt = lambda name: f'{100*(m[name]-1):+.2f}%'
            lines.append('| ' + c['case']['label'] + ' | ' + ('可审阅' if c['eligible_for_review'] else '诊断')
                         + ' | ' + ' | '.join(fmt(k) for k in ('commands_per_second','cpu_ns','total_cpu_ns_per_command','p99_us','pss_kib'))
                         + f" | {ab['favorable_pairs']['commands_per_second']}/6 |")
        lines += ['', f"原 ZIP：`{study}-original.zip`，SHA-256 `{expected}`；artifact `{artifact}` / job `{job}`。", '']
    lines += ['## 判断与定向复验理由', '',
              '**Header 暂不建议集成。** GET/hash50 局部改善约1%～2%，SET P16 与 mixed50 P16 有反向证据；get-p1 的 AA 吞吐0.93239、client CPU1.05540越界。该格AB单对1.45534继续保留为诊断，不当作45.5%收益。', '',
              '**Tracking 需要更长窗口和实际多 reactor。** peer TCP4 RESP2六对同向，但AA四对吞吐0.95022/1.05050/1.08418/1.02948，中位约+4.0%，大于AB的+2.27%；none TCP4控制多数轻微回退。Sync P99的AA四对0.78267/0.95537/0.75440/1.39964，因此AB中位−9.7%不能签稳定尾延迟改善。', '',
              '**Array 保留收益迹象与具体反面。** TCP4 n8/32KiB六对吞吐、CPU、P99同向；n16/32KiB六对吞吐回退。n8/64KiB单客户端服务PSS角色中位12330.5→13825.5KiB，逐对比值中位+12.55%。但同ELF的AA本身已有11068与13383–13839KiB双峰，AB两角色落入低档的次数分别3与1；不能把此差值直接归因SmallVec，也不能以省掉目录分配宣称驻留降低。复验保留实际smaps分项以核查来源。', '',
              '新的定向研究另行冻结源与配置，保留此轮全部原样本，不将重复轮次混池或用新阈值追认本轮。采用判断仍需包括普通命令、已启用能力连接、宽数组及持久化控制。', '',
              '## 原始数据与复算', '',
              '三个 original ZIP 保留 GitHub 实际上传的全部字节，包括完整原始日志、直方图、配置、source/build/ELF收据及正确性WAL。'
              '压缩包总计约19.3MB；工作流按原声明未上传ELF/rlib本体，不能称已在本地重新hash或重编译这些缺失二进制。', '',
              '`python3 summarize.py` 直接读取三个 ZIP，重新生成本报告和 `summary.json`；`audit/audit.py` 进一步核对逐客户端直方图、客户端CPU计数、源与收据链。'
              '审计脚本退出0只表示证据内部一致，不表示性能优化成立。', '',
              '额外的集成接合点与未实施的u32参数目录研究见 `integration-notes.md`。', '']
    (HERE / 'summary.json').write_text(json.dumps(report, indent=2) + '\n')
    (HERE / 'README.md').write_text('\n'.join(lines))
    print(json.dumps({'studies': len(report['studies']), 'performance_rows': sum(sum(v['row_counts'].values()) for v in report['studies'].values()),
                      'automatic_acceptance': False}))


if __name__ == '__main__':
    main()
