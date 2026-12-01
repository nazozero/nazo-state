#!/usr/bin/env python3
"""Audit cold-path JSON receipts/samples only; never open database images."""
import argparse
import hashlib
import json
from pathlib import Path
import statistics


def require(ok, message):
    if not ok:
        raise ValueError(message)


def read_json(path):
    return json.loads(path.read_text())


def fingerprint(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def case_key(case):
    return case['payload'], case['acknowledged'], case['image']


def case_folder(case):
    return f'p{case["payload"]}-n{case["acknowledged"]}-{case["image"]}'


def inventory_check(value):
    files = value['files']
    require(value['file_count'] == len(files), 'inventory file count')
    require(len({f['path'] for f in files}) == len(files), 'duplicate inventory name')
    require(value['bytes'] == sum(f['bytes'] for f in files), 'inventory bytes')
    require(value['allocated_bytes'] == sum(f['allocated_bytes'] for f in files), 'inventory allocation')
    require(value['directory_count'] >= 1 and all(f['bytes'] >= 0 and
            f['allocated_bytes'] >= 0 for f in files), 'invalid inventory values')


def logical_inventory(value):
    return {f['path']: f['bytes'] for f in value['files']}


def ratios(numerators, denominators):
    values = [a / b for a, b in zip(numerators, denominators)]
    require(len(values) == 3 and all(b > 0 for b in denominators), 'three positive denominator observations required')
    return dict(repetitions=[0, 1, 2], per_rep=values,
                median=statistics.median(values), minimum=min(values), maximum=max(values))


def show_ratio(value):
    return f'{value["median"]:.3f} [{value["minimum"]:.3f}, {value["maximum"]:.3f}]'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--results', type=Path, required=True)
    args = parser.parse_args()
    root = args.results.resolve()
    plan = read_json(root / 'plan.json')
    environment = read_json(root / 'environment.json')
    rows = read_json(root / 'observations.json')
    summary = read_json(root / 'summary.json')
    require(plan['executed'] and plan['rounds'] == 3, 'executed three-round plan required')
    require(plan['cache_policy'] == 'warm' and plan['timing_and_memory_passes_separate'], 'cache/pass policy')
    require(plan['passes'] == ['open/time', 'open/memory', 'checkpoint/time'], 'unexpected passes')
    variants = {name: engine for name, _, engine in plan['variants']}
    require(len(variants) == 2 and set(variants.values()) == {'serial', 'parallel'}, 'two expected engines')
    serial = next(k for k, v in variants.items() if v == 'serial')
    parallel = next(k for k, v in variants.items() if v == 'parallel')
    cases = plan['cases']
    require(len(cases) == 8 and len({case_key(c) for c in cases}) == 8, 'eight unique cases required')
    require({c['payload'] for c in cases} == {64, 4096} and
            {c['image'] for c in cases} == {'wal', 'snapshot'}, 'payload/image coverage')
    counts = sorted({c['acknowledged'] for c in cases})
    require(len(counts) == 2 and counts[1] == 8 * counts[0], 'eight-fold history required')
    require(len(rows) == plan['measurement_process_count'] == 144, '144 observations required')
    require(plan['preparation_process_count'] == 16, '16 preparations required')
    builds = {label: read_json(root / f'{label}-build.json') for label in variants}
    require(all(b['rustc'].startswith('rustc 1.100.0 ') for b in builds.values()), 'wrong compiler receipt')
    require(builds[serial]['rustc'] == builds[parallel]['rustc'], 'compiler receipts differ')
    for path in ('research/parallel-cold/main.rs', 'research/parallel-cold/Cargo.toml',
                 'research/parallel-cold/Cargo.lock'):
        require(builds[serial]['source_files'][path] == builds[parallel]['source_files'][path],
                'different cold probe input: ' + path)
    prepared, inputs = {}, []
    for case in cases:
        digests = set()
        for label, engine in variants.items():
            path = root / case_folder(case) / f'{label}-prepared.json'
            item = read_json(path)
            event = item['event']
            require(event['event'] == 'prepared' and event['successful_acks'] == case['acknowledged'], 'prepare ACK count')
            require(event['unacknowledged_operations'] == 0 and not event['preparation_is_timed'], 'prepare scope')
            expected = dict(engine=engine, **case, keys=plan['keys'], callers=plan['callers'], shards=plan['shards'])
            require(all(event['configuration'][k] == v for k, v in expected.items()), 'prepared configuration')
            inventory_check(item['files'])
            prepared[label, case_key(case)] = item
            digests.add(event['oracle_fnv1a64'])
            inputs.append(dict(path=str(path.relative_to(root)), sha256=fingerprint(path)))
        require(len(digests) == 1, 'equal logical histories have different verified final states')
    index, sample_count, sample_gaps, checks = {}, 0, [], []
    for row in rows:
        label, case, rep = row['variant'], row['case'], row['round']
        phase, memory = row['phase'], row['memory_observation']
        require(label in variants and row['engine'] == variants[label], 'engine identity')
        require(case in cases and rep in (0, 1, 2), 'case/round identity')
        require((phase, memory) in [('open', False), ('open', True), ('checkpoint', False)], 'pass identity')
        key = label, case_key(case), rep, phase, memory
        require(key not in index, 'duplicate observation')
        index[key] = row
        suffix = f'{label}-r{rep}-{phase}-' + ('memory' if memory else 'time')
        directory = root / case_folder(case) / suffix
        path = directory / 'receipt.json'
        receipt = read_json(path)
        require(receipt['passed'] and receipt['returncode'] == 0 and receipt['process_is_fresh'], 'failed/nonfresh observation')
        require(receipt['cache_policy'] == 'warm' and receipt['memory_observation'] == memory
                and receipt['primary_timing'] == (not memory), 'measurement boundary')
        require(receipt['ready']['event'] == 'ready' and receipt['done']['event'] == 'done'
                and receipt['verified']['event'] == 'verified', 'missing protocol event')
        require(receipt['ready']['phase'] == receipt['done']['phase'] == phase, 'phase handshake')
        require(receipt['done']['wall_ns'] == row['wall_ns'] > 0, 'wall time mismatch')
        prep = prepared[label, case_key(case)]
        require(receipt['verified']['successful_acks'] == case['acknowledged'] and
                receipt['verified']['live_keys'] == plan['keys'], 'verified ACK/live state mismatch')
        require(receipt['verified']['oracle_fnv1a64'] == prep['event']['oracle_fnv1a64'], 'post-open/checkpoint oracle')
        expected = dict(engine=variants[label], **case, keys=plan['keys'], callers=plan['callers'], shards=plan['shards'])
        require(all(receipt['ready']['configuration'][k] == v for k, v in expected.items()), 'measurement configuration')
        for field in ('files_before', 'files_after'):
            require(receipt[field] == row[field], 'observation inventory differs from receipt')
            inventory_check(receipt[field])
        require(logical_inventory(receipt['files_before']) == logical_inventory(prep['files']), 'logical input image changed')
        if phase == 'open':
            require(receipt['files_before'] == receipt['files_after'] == prep['files'], 'clean open mutated inventory')
        if memory:
            require(receipt['memory'] == row['memory'], 'memory record mismatch')
            m = row['memory']
            samples_path = directory / 'memory_samples.jsonl'
            samples = [json.loads(line) for line in samples_path.read_text().splitlines()]
            require(len(samples) == m['sample_count'] >= 2, 'memory sample count')
            gaps = [b['monotonic_ns'] - a['monotonic_ns'] for a, b in zip(samples, samples[1:])]
            require(all(g >= 0 for g in gaps) and max(gaps, default=0) == m['maximum_sample_gap_ns'], 'memory sample order/gap')
            expected_memory = dict(rss_before_kib=samples[0]['Rss_kib'], pss_before_kib=samples[0]['Pss_kib'],
                rss_kernel_hwm_before_kib=samples[0]['VmHWM_kib'], rss_kernel_hwm_after_kib=samples[-1]['VmHWM_kib'],
                rss_peak_sampled_kib=max(s['Rss_kib'] for s in samples), pss_peak_sampled_kib=max(s['Pss_kib'] for s in samples),
                rss_resident_after_open_kib=samples[-1]['Rss_kib'], pss_resident_after_open_kib=samples[-1]['Pss_kib'])
            require(all(m[k] == v for k, v in expected_memory.items()), 'memory statistics differ from raw samples')
            require(m['pss_peak_is_sampled_lower_bound'] and m['rss_hwm_includes_process_startup'], 'memory scope flags')
            sample_count += len(samples)
            sample_gaps.append(max(gaps, default=0))
            inputs.append(dict(path=str(samples_path.relative_to(root)), sha256=fingerprint(samples_path)))
        checks.append(dict(variant=label, case=case, round=rep, phase=phase, memory=memory, passed=True))
        inputs.append(dict(path=str(path.relative_to(root)), sha256=fingerprint(path)))
    require(len(index) == 144, 'observation index incomplete')
    series = {}
    for label in variants:
        for case in cases:
            k = case_key(case)
            series[label, k] = dict(
                open_wall_ns=[index[label,k,r,'open',False]['wall_ns'] for r in range(3)],
                checkpoint_wall_ns=[index[label,k,r,'checkpoint',False]['wall_ns'] for r in range(3)],
                rss_hwm_kib=[index[label,k,r,'open',True]['memory']['rss_kernel_hwm_after_kib'] for r in range(3)],
                pss_sampled_peak_kib=[index[label,k,r,'open',True]['memory']['pss_peak_sampled_kib'] for r in range(3)])
    require(len(summary) == 16, 'summary cell coverage')
    require({(r['variant'],case_key(r['case'])) for r in summary} == set(series), 'summary identities incomplete')
    for row in summary:
        values = series[row['variant'], case_key(row['case'])]
        for target, source in [('open_wall_ns_median','open_wall_ns'), ('checkpoint_wall_ns_median','checkpoint_wall_ns'),
                               ('open_rss_hwm_kib_median','rss_hwm_kib'), ('open_pss_sampled_peak_kib_median','pss_sampled_peak_kib')]:
            require(row[target] == statistics.median(values[source]), 'published summary differs from individual processes')
        require(row['repeats'] == 3 and row['pss_peak_is_sampled_lower_bound'], 'summary qualifications')
    paired, growth, files = [], [], []
    for case in cases:
        k = case_key(case)
        a, b = series[serial,k], series[parallel,k]
        paired.append(dict(case=case, denominator=serial, numerator=parallel,
                           absolute_per_rep={serial:a,parallel:b},
                           ratios={name:ratios(b[name],a[name]) for name in a}))
        for label in variants:
            before = prepared[label,k]['files']
            after = [index[label,k,r,'checkpoint',False]['files_after'] for r in range(3)]
            require(all(logical_inventory(a) == logical_inventory(after[0]) and
                        a['file_count'] == after[0]['file_count'] and
                        a['directory_count'] == after[0]['directory_count'] for a in after),
                    'checkpoint logical inventories differ across repetitions')
            files.append(dict(variant=label,case=case,before=before,after_checkpoint=after[0],
                              after_checkpoint_per_rep=after))
    for label in variants:
        for payload in (64,4096):
            for image in ('wal','snapshot'):
                low, high = series[label,(payload,counts[0],image)], series[label,(payload,counts[1],image)]
                growth.append(dict(variant=label,payload=payload,image=image,ack_counts=counts,
                                   live_keys=plan['keys'],history_multiplier=8,
                                   ratios={name:ratios(high[name],low[name]) for name in low}))
    report = dict(schema='parallel-cold-independent-audit-v1', data_valid=True, experiment_rerun=False,
        database_images_opened_or_scanned=False, measured_processes=144, preparations=16,
        full_value_oracle_success_receipts=160, equal_ack_history=True, all_clean_open_inventories_unchanged=True,
        warm_cache=True, memory_and_primary_timing_separate=True, raw_memory_samples=sample_count,
        maximum_memory_sample_gap_ns=max(sample_gaps), pss_peak_is_sampled_lower_bound=True,
        rss_hwm_includes_process_startup=True, checkpoint_memory_measured=False,
        static_checkpoint_copy=dict(
            commit='828c736c8e73a80f69ba1bb2c41c1189484290e5',
            durable_snapshot='src/durable.rs:307-327: live tables retained; full serialized snapshot Vec borrowed into checkpoint',
            extra_control_copy='src/parallel_journal.rs:223-224,245-252: new Vec of 40+payload.len(), copies the whole snapshot',
            lifetime='extra Vec remains alive through control Journal::checkpoint write/sync/rename/directory sync',
            peak_rss_pss_implication='open/memory observations do not measure or exclude checkpoint temporary memory'),
        variants=variants, cases=cases,
        key_count=plan['keys'], builds=builds, environment=environment, paired_by_repetition=paired,
        history_growth_by_repetition=growth, file_inventories=files, observation_checks=checks,
        input_fingerprints=inputs, primary_file_fingerprints={name:fingerprint(root/name) for name in
            ('plan.json','environment.json','observations.json','summary.json')},
        auditor_sha256=fingerprint(Path(__file__)),
        qualification='Receipt/sample validation only; the probe performed full-byte oracles. Warm lifecycle cost, not cold-media latency or hot throughput.')
    with (root/'AUDIT_COLD.json').open('x') as stream:
        json.dump(report,stream,indent=2,ensure_ascii=False,allow_nan=False)
        stream.write('\n')
    lines = ['# Cold-path 独立审计', '',
        '144/144 测量进程、16/16 准备进程的成功记录及完整值 oracle 事件通过核对；每个版本的已 ACK 数、live key 数与最终值摘要一致。审计只读取 JSON 回执和 RSS/PSS 样本，未读取数据库镜像，也未重跑实验。', '',
        f'所有结果为 warm-cache 生命周期成本；固定 live keys={plan["keys"]}，ACK 历史 {counts[0]:,} / {counts[1]:,}，3 个独立进程/格。主时间只用无 sampler 的进程，内存另跑。比值均为 {parallel}/{serial}，报告配对中位数 [最小, 最大]，不是中位数之比。', '',
        '## Open 墙钟时间', '', '| Payload / ACK / image | Serial 中位数 ms | Parallel 中位数 ms | 配对比值 |', '|---|---:|---:|---:|']
    for p in paired:
        c=p['case']; a=p['absolute_per_rep'][serial]; b=p['absolute_per_rep'][parallel]
        label=f'{c["payload"]} B / {c["acknowledged"]:,} / {c["image"]}'
        lines.append(f'| {label} | {statistics.median(a["open_wall_ns"])/1e6:.3f} | {statistics.median(b["open_wall_ns"])/1e6:.3f} | {show_ratio(p["ratios"]["open_wall_ns"])} |')
    lines += ['', '## Open 内存', '', 'RSS 使用新进程的内核 VmHWM，包含启动。PSS 为原始样本最大值的下界，不能当作精确峰值。表内绝对值为各自 3 进程的中位数；比值仍逐 rep 配对。', '',
              '| Payload / ACK / image | RSS serial / parallel MiB | RSS 配对比值 | PSS serial / parallel MiB | PSS 配对比值 |', '|---|---:|---:|---:|---:|']
    for p in paired:
        c=p['case']; a=p['absolute_per_rep'][serial]; b=p['absolute_per_rep'][parallel]
        label=f'{c["payload"]} B / {c["acknowledged"]:,} / {c["image"]}'
        lines.append(f'| {label} | {statistics.median(a["rss_hwm_kib"])/1024:.3f} / {statistics.median(b["rss_hwm_kib"])/1024:.3f} | {show_ratio(p["ratios"]["rss_hwm_kib"])} | {statistics.median(a["pss_sampled_peak_kib"])/1024:.3f} / {statistics.median(b["pss_sampled_peak_kib"])/1024:.3f} | {show_ratio(p["ratios"]["pss_sampled_peak_kib"])} |')
    lines += ['', '## Checkpoint 墙钟与文件成本', '', '克隆和 prerequisite open 位于 checkpoint 计时外；文件清单来自原始回执，未重新扫描镜像。', '',
              '| Payload / ACK / image | Serial / parallel ms | 配对比值 | 文件数 serial / parallel（前→后） | 逻辑字节 serial / parallel（前→后） |', '|---|---:|---:|---:|---:|']
    for p in paired:
        c=p['case']; a=p['absolute_per_rep'][serial]; b=p['absolute_per_rep'][parallel]
        ia=next(f for f in files if f['variant']==serial and f['case']==c)
        ib=next(f for f in files if f['variant']==parallel and f['case']==c)
        label=f'{c["payload"]} B / {c["acknowledged"]:,} / {c["image"]}'
        fcount=' / '.join(f'{f["before"]["file_count"]}→{f["after_checkpoint"]["file_count"]}' for f in (ia,ib))
        sizes=' / '.join(f'{f["before"]["bytes"]:,}→{f["after_checkpoint"]["bytes"]:,}' for f in (ia,ib))
        lines.append(f'| {label} | {statistics.median(a["checkpoint_wall_ns"])/1e6:.3f} / {statistics.median(b["checkpoint_wall_ns"])/1e6:.3f} | {show_ratio(p["ratios"]["checkpoint_wall_ns"])} | {fcount} | {sizes} |')
    lines += ['', '## 固定 live state，历史扩大 8 倍', '', '下面比值为同版本、同 payload/image、同 rep 的长历史/短历史。WAL 与已完成 snapshot 分开解释。', '',
              '| Variant / payload / image | Open time | RSS VmHWM | Sampled PSS | Checkpoint time |', '|---|---:|---:|---:|---:|']
    for g in growth:
        label=f'{g["variant"]} / {g["payload"]} B / {g["image"]}'
        lines.append('| '+label+' | '+' | '.join(show_ratio(g['ratios'][name]) for name in
                     ('open_wall_ns','rss_hwm_kib','pss_sampled_peak_kib','checkpoint_wall_ns'))+' |')
    lines += ['', '## Checkpoint 瞬时内存：本轮未测', '',
        '静态检查确认存在完整额外副本。固定 S3 828c736 的 `src/durable.rs:307–327` 保留全部 live tables，收集引用操作，然后分配完整 `postcard::to_stdvec` snapshot Vec 并借给 journal。`src/parallel_journal.rs:223–224,245–252` 的 `encode_control` 又分配 `40 + payload.len()` 的新 Vec，并复制整个 snapshot。第二份编码缓冲存活到 control `Journal::checkpoint` 的写帧、sync、rename、目录 sync 返回。', '',
        '因此这一阶段至少同时有 live values、原 snapshot 编码和 control 编码两份 Vec；1024 个 4 KiB 值对应额外副本约 4 MiB 加编码元数据。这里描述的是源码的数据复制和生存期，不是已经测得的 RSS/PSS 增量。分配器复用、前序 open 的高水位及采样间隔会影响可观察峰值。', '',
        '本轮 checkpoint 只有 time pass；open/memory 的平稳结果不能排除 checkpoint 的这份临时副本。本审计没有自行追加 checkpoint/memory 实验。若后续有明确针对这一风险的测量，应另报 checkpoint 阶段 PSS 样本和包含 prerequisite open 的 RSS 高水位，保持与主时间分离。', '',
        '## 资格与来源', '',
        f'- 共核对 {sample_count:,} 条原始内存样本；最大实际采样间隔 {max(sample_gaps)/1e6:.3f} ms。每个进程的原始间隔与样本数保留在回执。',
        '- 每个主时间/内存进程均有 ready→done→verified 事件；full-byte oracle 在计时和内存采样结束后执行。此处核对的是程序的成功 oracle 事件，不重读数据库声称再次做了字节比较。',
        '- 冷路径数值不加入热吞吐、CPU/op 或 P95/P99/P99.9 排名。三轮不形成冷路径尾延迟估计。',
        '- 本次两个版本比较 serial baseline 与当前 parallel。40 B 和 48 B 实验格式不可互开；没有把不同格式互开失败纳入计时，也未测量旧 40 B 实现的性能。',
        '- AUDIT_COLD.json 保留每 rep 比值、绝对值、完整文件/分配字节清单、全部观察检查以及输入指纹。',
        '', '完整构建身份：']
    for label,build in builds.items():
        lines += ['', f'- {label}: Git `{build["git_head"]}`，ELF SHA-256 `{build["binary_sha256"]}`；`{build["rustc"].splitlines()[0]}`。']
    (root/'AUDIT_COLD.md').write_text('\n'.join(lines)+'\n')
    print(json.dumps(dict(data_valid=True,observations=144,preparations=16,raw_memory_samples=sample_count,
                         maximum_sample_gap_ms=max(sample_gaps)/1e6,report=str(root/'AUDIT_COLD.md'))))


if __name__ == '__main__':
    main()
