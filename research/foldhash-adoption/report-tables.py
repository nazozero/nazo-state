import json
from pathlib import Path
p=Path(__file__).resolve().parent
n=json.loads((p/'native-summary.json').read_text());net=json.loads((p/'network-summary.json').read_text())
lines=['# Absolute measurements','', 'Six independent process medians; rate and instrumented latency runs are separate. Native RSS/PSS includes query/fixture memory, sampled after population; network includes server + client sampled peaks. `take` is GETDEL + replacement, `multi2` is an atomic two-key snapshot (Kevy locks all shards). Network Pipeline32 latency is the **entire 32-command round trip**, never divided by 32.','', '## Native Memory: main panel A','', '| Key / work / callers / keys / value B | Arm | Mops/s | CPU ns/op | RSS KiB | PSS KiB | P50 ns | P95 ns | P99 ns | P99.9 ns |','|---|---|---:|---:|---:|---:|---:|---:|---:|---:|']
for r in n['absolute']:
 if r['panel']!='hash96-results-a':continue
 label=f"{r['key']} / {r['work']} / {r['threads']} / {r['keys']} / {r['value_B']}"
 lines.append('| '+label+' | '+r['arm']+' | '+f"{r['ops_s']/1e6:.3f} | {r['cpu_ns_op']:.2f} | "+' | '.join(f"{r[k]:.1f}"for k in ['rss_kib','pss_kib','p50_ns','p95_ns','p99_ns','p999_ns'])+' |')
lines+=['','## TCP Memory service B','','| Work / callers / bytes | Arm | commands/s | Full CPU ns/cmd | Server CPU | Client CPU | RSS KiB | PSS KiB | P50 ns | P95 ns | P99 ns | P99.9 ns |','|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|']
for r in net['absolute']:
 lines.append(f"| {r['work']} / {r['threads']} / {r['bytes']} | {r['arm']} | {r['command_s']:.0f} | {r['cpu_ns_command']:.2f} | {r['server_cpu_ns_command']:.2f} | {r['client_cpu_ns_command']:.2f} | {r['memory']['rss_kib']:.1f} | {r['memory']['pss_kib']:.1f} | "+' | '.join(f"{r[k+'_ns']:.1f}"for k in ['p50','p95','p99','p999'])+' |')
lines+=['','## Fold / reference paired distributions','','Ratios are paired within the same seed/mode, then median; they need not equal the ratio of the absolute medians above. Min/max and wins retain every round.','', '| Panel / key / work / callers / keys / bytes | Ref | Throughput median [min,max], wins | CPU median [min,max], wins | P99.9 median [min,max], wins |','|---|---|---|---|---|']
for r in n['paired']:
 if 'alloc' in r['panel']:continue
 def f(m):
  x=r[m];return f"{x['median']:.3f} [{x['min']:.3f},{x['max']:.3f}], {x['wins']}/{x['n']}"
 lines.append('| '+f"{r['panel']} / {r['key']} / {r['work']} / {r['threads']} / {r['keys']} / {r['value_B']}"+' | '+r['reference']+' | '+' | '.join(f(k)for k in ['ops_s','cpu_ns_op','p999_ns'])+' |')
lines+=['','## Allocation diagnostics','','Separate instrumented ELF; one coverage process per cell/arm, not performance qualification. Counts include full API allocation and requested bytes in worker windows; build/query setup excluded.','', '| Key / work | Arm | Allocation calls | Requested bytes |','|---|---|---:|---:|']
for r in n['absolute']:
 if 'alloc'in r['panel']:lines.append(f"| {r['key']} / {r['work']} | {r['arm']} | {r['allocations']:.0f} | {r['allocated_bytes']:.0f} |")
(p/'TABLES.md').write_text('\n'.join(lines)+'\n')
