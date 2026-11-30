#!/usr/bin/env python3
"""Verify preserved profile evidence without rerunning any benchmark or sampler."""
import fcntl
import gzip
import hashlib
import json
import lzma
import os
from pathlib import Path

root = Path(__file__).resolve().parent
sha = lambda b: hashlib.sha256(b).hexdigest()
fd = os.open('/tmp/nazo-state-round5-timing.lock', os.O_RDWR | os.O_CREAT, 0o666)
try:
    fcntl.flock(fd, fcntl.LOCK_EX)
    plan = json.loads((root / 'PLAN.json').read_text())
    state = json.loads((root / 'STATE.json').read_text())
    assert state['complete']
    assert sha((root / 'PLAN.json').read_bytes()) == state['plan_sha256']
    rows = []
    for expected, job in zip(plan['jobs'], state['jobs'], strict=True):
        assert expected['name'] == job['name']
        out = root / job['name']
        receipt = json.loads((out / 'RECEIPT.json').read_text())
        assert receipt == job
        assert job['argv'] == expected['record_argv']
        assert job['elf_sha256_before'] == job['elf_sha256_after'] == plan['elf_sha256']
        data = lzma.decompress((out / 'perf.data.xz').read_bytes())
        script = gzip.decompress((out / 'perf-script.txt.gz').read_bytes())
        assert sha(data) == job['perf_data_sha256']
        assert len(data) == job['perf_data_bytes']
        assert sha(script) == job['perf_script_sha256']
        assert len(script) == job['perf_script_bytes']
        stderr = (out / 'report.stderr.log').read_text()
        empty_report = 'data has no samples!' in stderr
        assert empty_report and not script
        oracle = json.loads((out / 'benchmark.stdout.json').read_text())
        assert oracle['correct'] is True
        assert oracle['operations'] == oracle['completed_reads'] + oracle['completed_writes']
        rows.append({'name': job['name'], 'case': expected['case'], 'backend': expected['backend'],
                     'record_exit': job['returncode'], 'report_exit': job['report_returncode'],
                     'script_exit': job['script_returncode'], 'benchmark_correct': oracle['correct'],
                     'completed_calls': oracle['operations'], 'perf_data_bytes': len(data),
                     'perf_data_xz_bytes': (out/'perf.data.xz').stat().st_size,
                     'script_bytes': len(script), 'report_says_no_samples': empty_report,
                     'observed_stack_samples': 0, 'sample_attribution_available': False,
                     'record_elapsed_seconds': job['elapsed_seconds'],
                     'benchmark_phase_seconds': oracle['phase_ns']/1e9,
                     'raw_process_cpu_seconds': oracle['phase_cpu_ns']/1e9,
                     'artifact_roundtrip_verified': True})
    files = {}
    for path in sorted(root.rglob('*')):
        if path.is_file() and path.name not in {'ANALYSIS.json'}:
            content = path.read_bytes()
            files[str(path.relative_to(root))] = {'bytes':len(content), 'sha256':sha(content)}
    result = {'schema':1, 'plan_sha256':state['plan_sha256'], 'elf_sha256':plan['elf_sha256'],
              'fixed_jobs':4, 'attempted_jobs':len(rows), 'benchmark_correct_jobs':len(rows),
              'completed_calls':sum(r['completed_calls'] for r in rows),
              'observed_stack_samples':0, 'cpu_attribution_available':False,
              'conclusion':'software event counting succeeded in admission; these four cpu-clock record attempts produced no samples; zero exit is not sampling capability',
              'rows':rows, 'files':files}
    (root/'ANALYSIS.json').write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps({k:v for k,v in result.items() if k not in {'files','rows'}},indent=2))
finally:
    os.close(fd)
