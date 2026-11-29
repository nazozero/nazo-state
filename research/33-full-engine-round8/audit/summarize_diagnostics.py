#!/usr/bin/env python3
"""Summarize only the two complete independently audited diagnostic archives.

No measurement subprocess, benchmark, compiler, retry, data selection or normal
performance ratio is implemented here. --self-test uses tiny in-memory fixtures.
"""
import argparse
from datetime import datetime, timezone
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path

HERE = Path(__file__).resolve().parent
FIELD_MAP = {
    'pre_callback_ns': 'pre_ns', 'callback_ns': 'callback_ns',
    'post_callback_ns': 'post_ns', 'operation_wall_ns': 'wall_ns',
    'operation_cpu_ns': 'cpu_ns',
}
STAGES = ('pre_ns', 'callback_ns', 'post_ns')
COUNTERS = ('runtime_ns', 'runqueue_wait_ns', 'timeslices')
SPECS = {
    'original34': dict(count=34, operations=91_600_000,
        audit_name='audit_original_phases.py',
        audit_sha='800142cc1dcf00f8edd5757429c6ace05a895f3eb3ddfe2b51536c359b1650f7',
        plan_sha='c0d76aead5ecc0a45300093e204bc58deac616d2069932a104c4060c35755e7d',
        elf_sha='98f9460077298fed33fa328c640675da7457cd235be3b1a9840e971af215c6c1',
        labels={'baseline': 'F7 Baseline', 'candidate': 'C1 retirement', 'kevy': 'Kevy Embedded 7.0.0'}),
    'scheduler16': dict(count=16, operations=23_600_000,
        audit_name='audit_scheduler_diagnostic.py',
        audit_sha='ce231c051af0a0c41286f58dae09b8223cdde57eae6b53d11ddfa7cd2dc98094',
        plan_sha='e8cf13c0583db81e702bf7d7065e23dff81cad59125a0984806ffdc6987b18b9',
        elf_sha='f8d6ceb11cdfb8e215226311e4f6b7ee285f4119b7a76f03fa4bad7529147163',
        labels={'baseline': 'F7 Baseline', 'retirement': 'C1 retirement', 'candidate': 'C2 retirement + reverse normal release'}),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def load(path):
    return json.loads(Path(path).read_text())


def divide(numerator, denominator):
    return numerator / denominator if numerator is not None and denominator else None


def summarize_role(raw, audited):
    n, missing = raw['samples'], raw['missing_callback_samples']
    require(audited['samples'] == n and audited['missing_callbacks'] == missing,
            'raw/audited role counts differ')
    require(missing in (0, n), 'unexpected partially observed callback surface')
    sums, means, distributions = {}, {}, {}
    for field, short in FIELD_MAP.items():
        dist = raw[field]
        unavailable = missing > 0 and short in STAGES
        total = None if unavailable else sum(value * count for value, count in dist['histogram'])
        sums[short] = total
        means[short] = divide(total, dist['samples'])
        distributions[short] = audited['distributions'][field]
        expected_count = n - missing if short in STAGES else n
        require(dist['samples'] == expected_count, 'distribution count differs')
        for name in ('p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns'):
            require(dist.get(name) == distributions[short][name], 'raw/audited rank differs')
        audited_sums = audited.get('all_sample_sum_ns', audited.get('stage_sum_ns'))
        require(audited_sums[field] == total, 'raw/audited phase sum differs')
    joints = raw['slowest_joint_samples']
    require(len(joints) == min(n, 64), 'joint count differs')
    joint_sums = {f: None if missing > 0 and f in STAGES else sum(j[f] for j in joints)
                  for f in FIELD_MAP.values()}
    for joint in joints:
        if missing:
            require(all(joint[f] is None for f in STAGES), 'missing callback replaced by a number')
        else:
            require(sum(joint[f] for f in STAGES) == joint['wall_ns'], 'joint conservation differs')
    require([j['wall_ns'] for j in joints] == sorted((j['wall_ns'] for j in joints), reverse=True),
            'joint wall order differs')
    if 'top_joint_sum_ns' in audited:
        require(joint_sums == audited['top_joint_sum_ns'], 'audited joint sums differ')
        require((joints[0] if joints else None) == audited['slowest_actual_joint'], 'slowest sample differs')
    else:
        require(len(joints) == audited['verified_top_joint_samples'], 'audited joint count differs')
    return dict(samples=n, missing_callback_samples=missing, observed_callback_samples=n - missing,
                distributions=distributions, all_sample_sum_ns=sums, all_sample_mean_ns=means,
                top_joint_count=len(joints), top_joint_sum_ns=joint_sums,
                top_joint_stage_wall_fractions={f: divide(joint_sums[f], joint_sums['wall_ns']) for f in STAGES},
                slowest_actual_joint=joints[0] if joints else None, top_joint_samples=joints,
                scope='Systematically sampled operations; joint weights cover only retained samples; no marginal-rank addition or population P99.9.')


def summarize_scheduler(row, audited):
    require(len(row['workers']) == len(audited['workers']), 'scheduler worker count differs')
    workers = []
    for raw, checked in zip(row['workers'], audited['workers']):
        observed = raw['scheduler']
        require((raw['thread'], raw['cpu'], observed['status'], observed['delta']) ==
                (checked['thread'], checked['cpu'], checked['status'], checked['scheduler_delta']),
                'audited/raw worker identity or counters differ')
        workers.append(dict(thread=raw['thread'], cpu=raw['cpu'], reads=raw['reads'], writes=raw['writes'],
            thread_cpu_ns=raw['cpu_ns'], voluntary_switches=raw['voluntary_switches'],
            involuntary_switches=raw['involuntary_switches'], loop_wall_ns=checked['loop_wall_ns'],
            scheduler_status=observed['status'], scheduler_error=observed['error'],
            scheduler_delta=observed['delta'], before=observed['before'], after=observed['after'],
            read_observation_bracket_ns=observed['read_observation_bracket_ns'],
            scheduler_phase_window=raw['scheduler_phase_window']))
    available = [w for w in workers if w['scheduler_status'] == 'ok']
    all_available = len(available) == len(workers)
    total = {f: sum(w['scheduler_delta'][f] for w in workers) for f in COUNTERS} if all_available else None
    require(all_available == audited['all_scheduler_deltas_available'] and
            total == audited['sum_worker_scheduler_deltas'], 'audited cohort aggregation differs')
    return dict(workers=workers, workers_total=len(workers), workers_available=len(available),
                availability_fraction=divide(len(available), len(workers)),
                zero_runqueue_delta_workers=sum(w['scheduler_delta']['runqueue_wait_ns'] == 0 for w in available),
                positive_runqueue_delta_workers=sum(w['scheduler_delta']['runqueue_wait_ns'] > 0 for w in available),
                all_workers_delta_sum=total,
                runqueue_worker_ns_per_completed_op=divide(total['runqueue_wait_ns'], row['operations']) if total else None,
                runtime_worker_ns_per_completed_op=divide(total['runtime_ns'], row['operations']) if total else None,
                scope='Counters sum overlapping worker-time. Null means incomplete aggregate; raw zero remains zero. No role or individual-tail scheduler attribution.')


def preflight_audit(kind, audit_path):
    spec, checked = SPECS[kind], load(audit_path)
    require(checked['status'] == 'passed' and checked['independent'] is True, 'complete independent PASS required: ' + kind)
    require(checked['audit_source_sha256'] == spec['audit_sha'] == digest(HERE / spec['audit_name']),
            'auditor source identity differs: ' + kind)
    require(checked['plan_sha256'] == spec['plan_sha'] and checked['binary_sha256'] == spec['elf_sha'],
            'plan/ELF identity differs: ' + kind)
    count = checked['archived_processes'] if kind == 'original34' else checked['successful_processes']
    operations = checked['total_completed_operations'] if kind == 'original34' else checked['completed_operations']
    require(count == spec['count'] and operations == spec['operations'], 'audited panel incomplete: ' + kind)
    require(len(checked['observations']) == count, 'audited record list incomplete')
    return checked


def read_campaign(kind, audit_path, folder, checked):
    spec = SPECS[kind]
    count, operations = spec['count'], spec['operations']
    receipt_path, archive = folder / 'receipt.json', folder / 'runs.jsonl.gz'
    require(digest(receipt_path) == checked['campaign_receipt_sha256'], 'campaign receipt changed: ' + kind)
    receipt = load(receipt_path)
    require(receipt['complete'] is True and receipt['failures'] == [], 'campaign outcome incomplete: ' + kind)
    require(digest(archive) == checked['archive_sha256'] == receipt['archive_sha256'], 'archive changed: ' + kind)
    observations = checked['observations']
    records, raw_hash = [], hashlib.sha256()
    with gzip.open(archive, 'rb') as stream:
        for index, line in enumerate(stream):
            require(index < count and line.endswith(b'\n'), 'extra/incomplete record')
            raw_hash.update(line)
            raw = json.loads(line)
            job, audited = raw['job'], observations[index]
            require((job['id'], job['case'], job['backend']) ==
                    (audited['id'], audited['case'], audited['backend']), 'archive/audit order differs')
            require(raw['exit_code'] == 0 and 'error' not in raw, 'unsuccessful raw record')
            require(hashlib.sha256(raw['stdout'].encode()).hexdigest() == raw['stdout_sha256'], 'stdout digest differs')
            row = json.loads(raw['stdout'])
            require(row['correct'] is True and row['phases']['timing_admissible'] is False, 'diagnostic/oracle markers differ')
            audited_roles = audited['roles'] if kind == 'original34' else audited['phase_samples']['roles']
            roles = {role: summarize_role(row['phases'][role], audited_roles[role]) for role in ('read', 'write')}
            record = dict(campaign=kind, id=job['id'], case=job['case'], backend=job['backend'],
                implementation=spec['labels'][job['backend']], args=job['args'],
                stdout_sha256=raw['stdout_sha256'], operations=row['operations'],
                completed_reads=row['completed_reads'], completed_writes=row['completed_writes'],
                diagnostic_phase_wall_ns=row['phase_ns'], diagnostic_phase_cpu_ns=row['phase_cpu_ns'],
                worker_thread_cpu_sum_ns=sum(w['cpu_ns'] for w in row['workers']),
                voluntary_switches=sum(w['voluntary_switches'] for w in row['workers']),
                involuntary_switches=sum(w['involuntary_switches'] for w in row['workers']), roles=roles,
                scheduler=summarize_scheduler(row, audited) if kind == 'scheduler16' else None)
            records.append(record)
    require(len(records) == count and sum(r['operations'] for r in records) == operations, 'record coverage/work differs')
    require(raw_hash.hexdigest() == checked['raw_sha256'] == receipt['raw_sha256'], 'raw archive stream differs')
    binding = dict(audit_path=str(audit_path), audit_sha256=digest(audit_path), campaign=str(folder),
                   campaign_receipt_sha256=digest(receipt_path), archive_sha256=digest(archive),
                   raw_sha256=raw_hash.hexdigest(), plan_sha256=spec['plan_sha'],
                   binary_sha256=spec['elf_sha'], audit_source_sha256=spec['audit_sha'],
                   record_count=count, operations=operations, backend_meanings=spec['labels'])
    return records, binding


def number(value, scale=1, digits=3):
    return 'null' if value is None else f'{value / scale:.{digits}f}'


def markdown(data):
    lines = ['# Round-8 两份正式诊断：完整观测汇总', '',
        '本文件只汇总两个独立审计 PASS 的正式诊断档案，共 50 条。原 34 条中的 candidate 是 **C1 retirement**；scheduler 16 条中的 candidate 是 **C2 retirement＋正常路径逆序释放**。单次仪器化诊断不能提供正常性能倍率或 SLO。', '',
        '所有整数原始值、完整 top64 联合样本、读边界、每 worker 原始调度快照和差值均保留在同名 JSON；下表仅做单位换算，null 不换为零。机制解释须依据这些实际观测另行审读。', '',
        '## 输入绑定', '', '| 档案 | 条数 | 审计 SHA-256 | 原始流 SHA-256 |', '| --- | ---: | --- | --- |']
    for kind, binding in data['inputs'].items():
        lines.append(f"| {kind} | {binding['record_count']} | `{binding['audit_sha256']}` | `{binding['raw_sha256']}` |")
    for kind in SPECS:
        lines += ['', f'## {kind}：每角色样本与真实联合阶段', '',
            '样本列为总数/缺失 callback 数。阶段百分比是同一批 top64 实际操作的阶段总量除以其 wall 总量。最慢项保留同一操作的 pre/callback/post/wall/CPU；单位为 μs。不能相加不同操作的边际 P99。', '',
            '| ID / case / 实现 | 角色 | 样本/缺失 | top 数 | top pre/callback/post (%) | 最慢 pre/callback/post/wall/CPU (μs) |',
            '| --- | --- | ---: | ---: | --- | --- |']
        for record in (r for r in data['records'] if r['campaign'] == kind):
            for role, obs in record['roles'].items():
                fractions = '/'.join(number(obs['top_joint_stage_wall_fractions'][f], .01, 2) for f in STAGES)
                slow = obs['slowest_actual_joint']
                slowtext = '/'.join(number(slow[f], 1000) for f in FIELD_MAP.values()) if slow else 'null'
                label = f"{record['id']} / {record['case']} / {record['implementation']}"
                lines.append(f"| {label} | {role} | {obs['samples']}/{obs['missing_callback_samples']} | {obs['top_joint_count']} | {fractions} | {slowtext} |")
    lines += ['', '## scheduler16：完整进程调度观测', '',
        'runtime 和 runqueue 均为八个 worker 的重叠 worker-time 总量，不能替换进程 elapsed time；只要任一 worker 不可用，总量即为 null。zero 列只记录原始零值，不证明没有等待。上下文切换为本次 worker 边界的原始差值之和。', '',
        '| ID / case / 实现 | 可用 worker | zero / positive wait | Σ runtime (ms) | Σ runqueue (ms) | Σ timeslices | voluntary / involuntary |',
        '| --- | ---: | ---: | ---: | ---: | ---: | ---: |']
    for record in (r for r in data['records'] if r['campaign'] == 'scheduler16'):
        scheduler = record['scheduler']
        total = scheduler['all_workers_delta_sum'] or {f: None for f in COUNTERS}
        lines.append(f"| {record['id']} / {record['case']} / {record['implementation']} | {scheduler['workers_available']}/{scheduler['workers_total']} | {scheduler['zero_runqueue_delta_workers']} / {scheduler['positive_runqueue_delta_workers']} | {number(total['runtime_ns'], 1e6)} | {number(total['runqueue_wait_ns'], 1e6)} | {number(total['timeslices'], digits=0)} | {record['voluntary_switches']} / {record['involuntary_switches']} |")
    lines += ['', '## scheduler16：全部 worker 差值', '',
        '此表使用原始整数纳秒和计数，不做残差分解。原始文本、前后累计计数、错误、全部读时间戳和线程 CPU 边界见 JSON。', '',
        '| ID | thread / CPU | 状态 | Δ runtime ns | Δ runqueue ns | Δ timeslices | thread CPU ns | voluntary / involuntary |',
        '| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |']
    for record in (r for r in data['records'] if r['campaign'] == 'scheduler16'):
        for worker in record['scheduler']['workers']:
            delta = worker['scheduler_delta'] or {f: None for f in COUNTERS}
            values = [str(delta[f]) if delta[f] is not None else 'null' for f in COUNTERS]
            lines.append(f"| {record['id']} | {worker['thread']} / {worker['cpu']} | {worker['scheduler_status']} | {' | '.join(values)} | {worker['thread_cpu_ns']} | {worker['voluntary_switches']} / {worker['involuntary_switches']} |")
    lines += ['', '## 解释边界', '',
        '- 抽样固定在每线程 1024 的倍数，可能与角色/key 周期别名；这些角色样本未达到 100k，不作 P99.9 总体断言。',
        '- pre 包括 hash/probe/lock admission/lookup；post 包括 publish/unlock/retirement/return。它们不能单独标为纯锁等待或析构时间。',
        '- worker 的聚合 runqueue 差值不能分给读写角色；top64 没有 worker/op ID，不能把某个尾样本归因于某个调度增量。',
        '- schedstat 和 CPU/wall 边界、内核更新时机不同；wall − CPU − runqueue 不是精确 blocked time。',
        '- 观察不能直接计数第二次 park/wake、证明 cache/coherence 流量或 host steal；共享 advisory lock 也不等于物理宿主独占。',
        '- 同 ELF 的预定正常矩阵负责性能结论；这里不计算跨 ELF 倍率，不从诊断生成 C2 正常性能倍率。', '']
    return '\n'.join(lines)


def self_test():
    def fixture(missing=False):
        joints = [dict(pre_ns=None if missing else 2, callback_ns=None if missing else 3,
                       post_ns=None if missing else 5, wall_ns=10, cpu_ns=4)]
        raw = dict(samples=1, missing_callback_samples=int(missing), slowest_joint_samples=joints)
        audited = dict(samples=1, missing_callbacks=int(missing), distributions={}, all_sample_sum_ns={})
        for field, key in FIELD_MAP.items():
            absent = missing and key in STAGES
            value = None if absent else joints[0][key]
            d = dict(samples=0 if absent else 1, histogram=[] if absent else [[value, 1]],
                     p50_ns=value, p95_ns=value, p99_ns=value, p999_ns=None, max_ns=value)
            raw[field] = d
            audited['distributions'][field] = {k: v for k, v in d.items() if k != 'histogram'}
            audited['all_sample_sum_ns'][field] = value
        audited.update(top_joint_sum_ns=joints[0], slowest_actual_joint=joints[0])
        return raw, audited
    a = summarize_role(*fixture())
    require(a['top_joint_stage_wall_fractions'] == dict(pre_ns=.2, callback_ns=.3, post_ns=.5), 'native fixture failed')
    b = summarize_role(*fixture(True))
    require(b['all_sample_sum_ns']['pre_ns'] is None and b['all_sample_sum_ns']['wall_ns'] == 10, 'null fixture failed')
    empty, audited_empty = fixture()
    empty.update(samples=0, slowest_joint_samples=[])
    audited_empty.update(samples=0, top_joint_sum_ns={f: 0 for f in FIELD_MAP.values()}, slowest_actual_joint=None)
    for field in FIELD_MAP:
        empty[field] = dict(samples=0, histogram=[])
        audited_empty['distributions'][field] = dict(samples=0, p50_ns=None, p95_ns=None, p99_ns=None, p999_ns=None, max_ns=None)
        audited_empty['all_sample_sum_ns'][field] = 0
    c = summarize_role(empty, audited_empty)
    require(c['slowest_actual_joint'] is None and c['all_sample_mean_ns']['wall_ns'] is None, 'empty role gained a latency')
    delta = dict(runtime_ns=10, runqueue_wait_ns=0, timeslices=1)
    raw_worker = dict(thread=0, cpu=1, reads=5, writes=5, cpu_ns=8,
        voluntary_switches=0, involuntary_switches=1, scheduler_phase_window={},
        scheduler=dict(status='ok', error=None, delta=delta, before={}, after={}, read_observation_bracket_ns={}))
    checked_worker = dict(thread=0, cpu=1, status='ok', scheduler_delta=delta, loop_wall_ns=12)
    sr = dict(operations=10, workers=[raw_worker])
    sa = dict(workers=[checked_worker], all_scheduler_deltas_available=True, sum_worker_scheduler_deltas=delta)
    zero = summarize_scheduler(sr, sa)
    require(zero['workers_available'] == 1 and zero['zero_runqueue_delta_workers'] == 1 and
            zero['runqueue_worker_ns_per_completed_op'] == 0, 'raw zero became unavailable')
    raw_worker['scheduler'].update(status='unavailable', delta=None, error='synthetic unavailable')
    checked_worker.update(status='unavailable', scheduler_delta=None)
    sa.update(all_scheduler_deltas_available=False, sum_worker_scheduler_deltas=None)
    unavailable = summarize_scheduler(sr, sa)
    require(unavailable['workers_available'] == 0 and unavailable['all_workers_delta_sum'] is None and
            unavailable['runqueue_worker_ns_per_completed_op'] is None, 'unavailable became zero aggregate')
    require(divide(None, 2) is None and divide(0, 2) == 0 and divide(0, 0) is None, 'null/zero denominator failed')
    require(SPECS['original34']['labels']['candidate'] != SPECS['scheduler16']['labels']['candidate'], 'backend identity conflated')
    print(json.dumps(dict(status='passed', synthetic_only=True, benchmark_executed=False,
                         formal_data_read=False, source_sha256=digest(__file__),
                         checks=['within-operation composition', 'missing stage remains null',
                                 'empty role has no latency', 'scheduler raw zero retained',
                                 'unavailable scheduler aggregate stays null',
                                 'available zero distinct from null', 'different candidate identities'])))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--original-audit', type=Path, default=Path('/tmp/nazo-p8-phases-analysis-9a14c82de1a3/audit.json'))
    parser.add_argument('--original-campaign', type=Path, default=Path('/tmp/nazo-p8-phases-9a14c82de1a3'))
    parser.add_argument('--scheduler-audit', type=Path, default=Path('/tmp/nazo-p8-scheduler-analysis-9a14c82de1a3/INDEPENDENT_AUDIT.json'))
    parser.add_argument('--scheduler-campaign', type=Path, default=Path('/tmp/nazo-p8-scheduler-9a14c82de1a3'))
    parser.add_argument('--output', type=Path, default=HERE)
    parser.add_argument('--self-test', action='store_true')
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    for path in (args.original_audit, args.scheduler_audit):
        require(path.is_file(), 'wait for completed independent audit: ' + str(path))
    outputs = [args.output / ('DIAGNOSTIC_FINDINGS.' + extension) for extension in ('json', 'md')]
    require(not any(p.exists() for p in outputs), 'refusing to overwrite prior findings')
    os.sched_setaffinity(0, {0})
    with open('/tmp/nazo-state-round5-timing.lock', 'a+b') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        before = {str(p): digest(p) for p in (args.original_audit, args.scheduler_audit)}
        campaigns = (('original34', args.original_audit, args.original_campaign),
                     ('scheduler16', args.scheduler_audit, args.scheduler_campaign))
        # Both complete independent gates precede opening either raw archive.
        audited = {kind: preflight_audit(kind, audit) for kind, audit, _ in campaigns}
        records, inputs = [], {}
        for kind, audit, folder in campaigns:
            rows, binding = read_campaign(kind, audit, folder, audited[kind])
            records.extend(rows)
            inputs[kind] = binding
        require(len(records) == 50, 'full 50-record coverage required')
        require(all(digest(p) == wanted for p, wanted in before.items()), 'audit changed while summarizing')
        data = dict(schema='round8-audited-diagnostic-findings-v1', status='verified_numeric_summary',
                    generated_utc=datetime.now(timezone.utc).isoformat(), source_sha256=digest(__file__),
                    measurement_executed=False, normal_performance_claim=False, inputs=inputs,
                    coverage=dict(records=50, roles=100, operations=sum(r['operations'] for r in records),
                                  scheduler_workers=sum(r['scheduler']['workers_total'] for r in records if r['scheduler'])),
                    mechanism_interpretation=[], records=records)
        args.output.mkdir(parents=True, exist_ok=True)
        outputs[0].write_text(json.dumps(data, indent=2, ensure_ascii=False) + '\n')
        outputs[1].write_text(markdown(data))
    print(json.dumps(dict(status=data['status'], coverage=data['coverage'],
                         outputs={str(p): digest(p) for p in outputs}), ensure_ascii=False))


if __name__ == '__main__':
    main()
