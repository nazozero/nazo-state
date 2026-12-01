"""Recompute #71 and #73 from selected public CSV fields. Python 3, no dependencies."""
import csv
import sys
from collections import defaultdict
from pathlib import Path
from statistics import median


def paired(rows):
    by_rep = defaultdict(dict)
    for row in rows:
        arm = row["arm"]
        assert arm not in by_rep[row["rep"]]
        by_rep[row["rep"]][arm] = row
    for rep in sorted(by_rep, key=int):
        nazo, kevy = by_rep[rep]["nazo"], by_rep[rep]["kevy"]
        assert nazo["n"] == kevy["n"] and nazo["position"] == kevy["position"]
        yield nazo, kevy


def throughput(row):
    return int(row["n"]) * 1000 / int(row["wall_ns"])  # M requests/s


def interval(row):
    """Partition per-op wall ns at four callers using the published timer boundaries."""
    ops = int(row["n"])
    wall = int(row["wall_ns"])
    worker_cpu = int(row["worker_cpu_ns"])
    active_non_cpu = int(row["non_cpu_worker_wall_ns"])
    return (worker_cpu / (4 * ops), active_non_cpu / (4 * ops),
            (4 * wall - worker_cpu - active_non_cpu) / (4 * ops))


def report():
    with Path(__file__).with_name("public-extract.csv").open() as f:
        rows = list(csv.DictReader(f))
    assert len(rows) == 280
    assert all(int(r["errors"]) == 0 and int(r["oracle"]) == int(r["keys"]) for r in rows)
    print("#71 uninstrumented throughput (M/s), per-arm and paired; CPU N/K; independent API P99.9 N/K")
    for site in ("1", "2"):
        for work in ("read", "mix20"):
            common = [r for r in rows if r["source_issue"] == "71" and r["site"] == site and r["work"] == work]
            pairs = list(paired(r for r in common if r["stage"] == "rate"))
            tails = list(paired(r for r in common if r["stage"] == "tail"))
            assert len(pairs) == len(tails) == (5 if site == "1" else 3)
            nrate = median(throughput(n) for n, k in pairs)
            krate = median(throughput(k) for n, k in pairs)
            ratios = [throughput(n) / throughput(k) for n, k in pairs]
            cpu = median(int(n["cpu_ns"]) / int(k["cpu_ns"]) for n, k in pairs)
            p999 = median(int(n["p999"]) / int(k["p999"]) for n, k in tails)
            print(f"site={site} {work} arms={nrate:.3f}/{krate:.3f} arm_medians_ratio={nrate/krate:.3f} "
                  f"paired={median(ratios):.3f} reps={','.join(f'{v:.3f}' for v in ratios)} "
                  f"process_cpu={cpu:.3f} api_p999={p999:.3f}")
    print("\n#73 six pairs per cell; wall delta decomposition is Nazo minus Kevy, ns/operation at four callers.")
    print("site work operations throughput process_CPU worker_CPU  delta_workerCPU/4  delta_active_nonCPU/4  delta_residual")
    for site in ("1", "2"):
        for work in ("read", "mix20"):
            for count in (131072, 1048576, 6400000):
                pairs = list(paired(r for r in rows if r["family"] == "fixed_work" and
                                    r["site"] == site and r["work"] == work and int(r["n"]) == count))
                assert len(pairs) == 6
                ratios = [median(int(n[c]) / int(k[c]) for n, k in pairs)
                          for c in ("cpu_ns", "worker_cpu_ns")]
                tps = median(throughput(n) / throughput(k) for n, k in pairs)
                delta = [median(interval(n)[i] - interval(k)[i] for n, k in pairs) for i in range(3)]
                print(site, work, count, *(f"{v:.3f}" for v in (tps, *ratios, *delta)))
    print("\n#73 site 2 measured worker CPU ratios at each segment of one long run; "
          "independent short and controller full-touch controls")
    for work in ("read", "mix20"):
        runs = [r for r in rows if r["family"] == "touch_segments" and r["work"] == work]
        long = list(paired(r for r in runs if int(r["n"]) == 6400000))
        def cuts(row):
            cuts = [0, int(row["prefix_cpu_ns_1"]), int(row["prefix_cpu_ns_2"]), int(row["worker_cpu_ns"])]
            return [y - x for x, y in zip(cuts, cuts[1:])]
        values = [median(cuts(n)[i] / cuts(k)[i] for n, k in long) for i in range(3)]
        for mode in ("value", "touch"):
            short = list(paired(r for r in runs if int(r["n"]) == 131072 and r["mode"] == mode))
            assert len(short) == len(long) == 6
            values.append(median(int(n["worker_cpu_ns"]) / int(k["worker_cpu_ns"]) for n, k in short))
        print(work, *(f"{v:.3f}" for v in values))


def reconstruct_mix_trace(seed=0xA7317700):
    """Enumerate #73 rep 0 requests, without opening an engine or taking timings."""
    mask = (1 << 64) - 1
    def stream(worker):
        state = seed ^ (((worker + 1) * 0xF109E8ACD84B780A) & mask)
        while True:
            state = (state + 0x9E3779B97F4A7C15) & mask
            z = ((state ^ (state >> 30)) * 0xBF58476D1CE4E5B9) & mask
            z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & mask
            yield z ^ (z >> 31)
    streams = [stream(i) for i in range(4)]
    changed_keys = set()
    writes = 0
    previous = 0
    print("\n#73 mix20 rep 0 exact trace: total, writes, content-changing writes, repeated writes, repeated share")
    for total in (131072, 1048576, 6400000):
        for rng in streams:
            for _ in range((total - previous) // 4):
                key = next(rng) % 65536
                if next(rng) % 5 == 0:
                    writes += 1
                    changed_keys.add(key)
        previous = total
        repeated = writes - len(changed_keys)
        print(total, writes, len(changed_keys), repeated, f"{repeated / writes:.3%}")


if __name__ == "__main__":
    report()
    if "--mix-trace" in sys.argv[1:]:
        reconstruct_mix_trace()
