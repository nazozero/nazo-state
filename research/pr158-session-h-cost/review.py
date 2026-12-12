"""All medians are per process. Compare in-round, never divide published medians."""
import collections
import json
import statistics
import sys

median = statistics.median
d = collections.defaultdict(dict)
for line in open(sys.argv[1]):
    x = json.loads(line)
    key = x['op'], x['n'], x['p'], x['size']
    ix = (x['r'], x['arm'])
    assert ix not in d[key]
    d[key][ix] = x

primary = 'main fresh foundation repeat2 hiobs hgate htick htotal hlane'.split()
arms = sys.argv[2:] or primary
for key, data in sorted(d.items()):
    rounds = sorted({r for r, _ in data if all((r, a) in data for a in arms)})
    if not rounds:
        continue
    print(*key, len(rounds), 'rounds')
    for a in arms:
        current = [data[r, a] for r in rounds]
        base = [data[r, arms[0]] for r in rounds]
        assert all(x['work'] == y['work'] for x, y in zip(current, base))
        absolute = []
        delta = []
        for f in ['qps', 'cpu', 'p99', 'pss']:
            v = median(x[f] for x in current)
            absolute.append(f'{v/1000:.2f}' if f == 'p99' else str(v))
            ratios = [100 * (x[f] / y[f] - 1) for x, y in zip(current, base)]
            wins = sum((t > 0 if f == 'qps' else t < 0) for t in ratios)
            delta.append(f'{median(ratios):+.2f}({wins})')
        print(a, *absolute, *delta)
