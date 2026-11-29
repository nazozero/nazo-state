#!/usr/bin/env python3
"""Summarize complete diagnostic rows without dropping unfavorable cases."""
import argparse
import collections
import csv
import json
from pathlib import Path
import statistics

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('directory',type=Path)
    args=p.parse_args();root=args.directory
    rows=list(csv.DictReader((root/'trials.csv').open()))
    manifest=json.loads((root/'manifest.json').read_text())
    groups=collections.defaultdict(list)
    for r in rows:
        groups[(r['workload'],int(r['n']),int(r['workers']),r['variant'])].append(r)
    out=['# Diagnostic matrix: '+manifest['suite'],'',
         '**Classification: shared-host diagnostics; exclusive physical resources not established.**','',
         f"Source commit: `{manifest['source_commit']}`. Binary SHA-256: `{manifest['binary_sha256']}`.",
         f"Retained runs: **{len(rows)}**; per-case repetitions: **{manifest['trials']}**. Exact raw samples and commands: `raw.jsonl.gz`; all aggregate rows: `trials.csv`.",'',
         'All medians and ranges use the complete repetitions. Separate phase medians need not sum to the median lifecycle cost. Whole-process CPU/RSS is in the CSV with its separate scope; it is not hot-path CPU cost.','',
         '## Foreground bursts and complete expiry cycles','',
         f"Fixed total {manifest['fixed_foreground_total_operations']:,} operations per foreground run (the smoke suite overrides this with its recorded small cases). Partitioned cases change the per-thread working set with thread count. A cycle includes foreground, notification maintenance and terminal expiry of every slot. Construction/population is excluded. Latency percentiles are nearest-rank statistics of the retained sampled operations.",'',
         '| Workload | Slots | Threads | Control | Foreground median ns/op | Cycle median ns/op | Cycle range ns/op | Sample p99 median ns | Sample p99.9 median ns | Known layout bytes |',
         '| --- | ---: | ---: | --- | ---: | ---: | --- | ---: | ---: | ---: |']
    for (w,n,t,v),rs in sorted(groups.items()):
        if not w.startswith(('read','extend','shorten','reset')):continue
        fg=[float(r['foreground_ns'])/int(r['successful']) for r in rs]
        cy=[float(r['lifecycle_ns'])/int(r['successful']) for r in rs]
        q99=[float(r['sample_p99_ns']) for r in rs];q999=[float(r['sample_p99.9_ns']) for r in rs]
        out.append(f'| {w} | {n:,} | {t} | {v} | {statistics.median(fg):.3f} | {statistics.median(cy):.3f} | {min(cy):.3f}–{max(cy):.3f} | {statistics.median(q99):.0f} | {statistics.median(q999):.0f} | {int(rs[0]["layout_bytes"]):,} |')
    out+=['','## Maintenance cycles','',
          'Values are medians across runs of the average per-cycle cost, divided by the completed cycle count recorded in each run (five for the initial/strengthened suites). Foreground includes all mutations/preparation for that cycle; cleanup is the measured final sweep. The separately recorded reset is excluded. Record checks count fixed slots, including empty ones. Index probes have implementation-specific meanings and are not comparable hardware events.','',
          '| Workload | Slots | Control | Preparation median µs | Cleanup median µs | Complete cycle median µs | Cycle range µs | Examined slots/cycle | Index probes/cycle |',
          '| --- | ---: | --- | ---: | ---: | ---: | --- | ---: | ---: |']
    for (w,n,t,v),rs in sorted(groups.items()):
        if w.startswith(('read','extend','shorten','reset')):continue
        count=int(rs[0]['successful'])
        fg=[float(r['foreground_ns'])/count/1000 for r in rs]
        cl=[float(r['maintenance_ns'])/count/1000 for r in rs]
        cy=[float(r['lifecycle_ns'])/count/1000 for r in rs]
        ex=statistics.median(float(r['examined'])/count for r in rs)
        pr=statistics.median(float(r['index_probes'])/count for r in rs)
        out.append(f'| {w} | {n:,} | {v} | {statistics.median(fg):.3f} | {statistics.median(cl):.3f} | {statistics.median(cy):.3f} | {min(cy):.3f}–{max(cy):.3f} | {ex:.1f} | {pr:.1f} |')
    out+=['','## Limits','',
          'These are fixed-slot, explicit-time, non-durable component experiments. They do not compare complete Nazo-State/Valkey/Kevy semantics. They do not establish novelty, hardware-isolated performance, steady-state tails, writer/cleaner overlap, reclamation under arbitrary reader holds, or a replacement architecture. Raw evidence is retained to guide and falsify the next experiment.','']
    (root/'summary.md').write_text('\n'.join(out))
    print('summarized',len(rows),'rows',len(groups),'complete cases')

if __name__=='__main__':main()
