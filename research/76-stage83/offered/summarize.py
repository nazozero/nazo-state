import hashlib,json,statistics as stat
from pathlib import Path
d=Path(__file__).resolve().parent
plan=(d/'plan.json').read_bytes()
identity=json.loads(plan)
rows=[json.loads(line) for line in (d/'rows.jsonl').read_text().splitlines()]
assert len(rows)==10 and len({(r['arm'],r['rep']) for r in rows})==10
for r in rows:
    assert r['plan_sha256']==hashlib.sha256(plan).hexdigest()
    assert r['elf_sha256']==identity['elf'][r['arm']]
    assert r['passed'] and r['correct'] and r['errors']==0
    assert r['reads']['offered']==r['reads']['completed']+r['reads']['refused']==120000
    assert r['writes']['commands']==320
print('| 版本 | 完成范围 | 客户端拒绝总数 | 到达至发送 P95/P99/P99.9 ms | 发送至解析 P95/P99/P99.9 ms | 到达至解析 P95/P99/P99.9 ms |')
print('|---|---:|---:|---:|---:|---:|')
for arm in ('candidate','fc14d56a'):
    g=[r['reads'] for r in rows if r['arm']==arm]
    times=lambda scope: '/'.join(f"{stat.median(r[scope][p] for r in g)/1e6:.3f}" for p in ('p95','p99','p999'))
    c=[r['completed'] for r in g]
    print(f"| {arm} | {min(c)}–{max(c)} | {sum(r['refused'] for r in g)} | {times('generator_ns')} | {times('tcp_ns')} | {times('e2e_ns')} |")
assert all(not r['matched_complete'] for r in rows)
