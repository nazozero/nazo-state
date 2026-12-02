"""Read the fixed evidence files. Print numerical results only."""
import csv
import hashlib
import io
import json
from pathlib import Path
import statistics
import tarfile
from urllib.request import Request, urlopen
import zipfile

HERE = Path(__file__).resolve().parent
REPOSITORY = 'https://raw.githubusercontent.com/nazozero/nazo-state/'
manifest = json.loads((HERE / 'metrics-evidence.json').read_text())
ratio_metrics = ('ops_s', 'cpu_ns_op', 'peak_rss_kib', 'peak_pss_kib',
                 'aggregate_p95_ns', 'aggregate_p99_ns', 'aggregate_p999_ns')
for entry in manifest:
    path = entry['path']
    url = REPOSITORY + entry['source_commit'] + '/' + path
    with urlopen(Request(url, headers={'User-Agent': 'U51-evidence-replay'}), timeout=45) as response:
        data = response.read(entry['size'] + 1)
    assert len(data) == entry['size']
    assert hashlib.sha256(data).hexdigest() == entry['sha256']
    assert hashlib.sha1(b'blob ' + str(len(data)).encode() + b'\0' + data).hexdigest() == entry['git_blob']
    if 'verified_members' in entry:
        with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as archive:
            hashes = {Path(member.name).name: hashlib.sha256(archive.extractfile(member).read()).hexdigest()
                      for member in archive if member.isfile()}
        assert hashes == entry['verified_members']
    if path.endswith('/native-pairs.csv'):
        cells = {}
        for row in csv.DictReader(io.StringIO(data.decode())):
            metric = row['metric']
            if metric not in ratio_metrics:
                continue
            required_pass = 'latency' if metric.startswith('aggregate_') else 'throughput'
            if row['observer'] != required_pass:
                continue
            ratios = [float(row['r' + str(n)]) for n in range(1, 6)]
            calculated = statistics.median(ratios)
            assert calculated == float(row['median'])
            cells.setdefault((row['case'], row['reference']), {})[metric] = calculated
        for case in [('get-large', 'af3'), ('get-large', 'kevy'), ('mixed20', 'kevy'), ('tx2', 'af3')]:
            print(case, [round(cells[case][name], 4) for name in ratio_metrics])
    if path.endswith('-original.zip'):
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            rows = [json.loads(line) for line in archive.open('run/hour/samples.jsonl')]
            measured = [row for row in rows if row['phase'] == 'minute']
            assert len(measured) == 60 and sorted(row['minute'] for row in measured) == list(range(1, 61))
            for start, end in [(10, 19), (50, 59)]:
                sample = [row['processes']['server'] for row in measured if start <= row['minute'] <= end]
                print(path.split('/')[-1], start, end,
                      [statistics.median(row[key] for row in sample) for key in ('rss_KiB', 'pss_KiB')])
    if path.endswith(('/remote-memory.json', '/remote-sync.json')):
        hour = json.loads(data)['hour']
        print(path.split('/')[-1], hour['completed'], hour['cutoff'], hour['rejected'], hour['errors'],
              hour['throughput_completed_per_s'], hour['full_lifecycle_total_us_per_completed_op'],
              hour['stages']['due_to_reply'])
print('content identities verified', len(manifest))
