from pathlib import Path
import tempfile, subprocess, time, csv, os, statistics

BIN = os.environ["PROBE"]
PATH = os.environ["DB_ROOT"]
fields = [
    "round",
    "mode",
    "shape",
    "policy",
    "ops",
    "qps",
    "p99_us",
    "frames",
    "wal_bytes",
    "cpu_us",
    "read_samples",
    "read_p99_us",
    "pss_kib",
]


def run(root):
    for mode in ["sync", "write"]:
        for w, p, reads in [(1, 16, ""), (4, 1, ""), (4, 16, ""), (4, 1, "read")]:
            total = 2048 if mode == "sync" else 32768
            n = total // (w * p)
            for r in range(4):
                for pol in (["strict", "early"] if r % 2 == 0 else ["early", "strict"]):
                    with tempfile.TemporaryDirectory(dir=root) as name:
                        import resource, shutil, struct, zlib

                        before = resource.getrusage(resource.RUSAGE_CHILDREN)
                        result = subprocess.check_output(
                            [BIN, pol, mode, name, str(w), str(p), str(n), reads],
                            text=True,
                        ).split()
                        after = resource.getrusage(resource.RUSAGE_CHILDREN)
                        cpu = (
                            (
                                after.ru_utime
                                + after.ru_stime
                                - before.ru_utime
                                - before.ru_stime
                            )
                            * 1e6
                            / (w * p * n)
                        )
                        data = Path(name, "state.wal").read_bytes()
                        i = 8
                        frames = 0
                        while i < len(data):
                            length, inv, crc = struct.unpack_from("<QQI", data, i)
                            assert length ^ inv == (1 << 64) - 1
                            v = data[i + 20 : i + 20 + length]
                            assert len(v) == length and zlib.crc32(v) == crc
                            i += 20 + length
                            frames += 1
                        assert frames == int(result[5]) == w * p * n
                        yield dict(
                            zip(
                                fields,
                                [
                                    r,
                                    mode,
                                    f"{w}x{p}" + reads,
                                    pol,
                                    result[5],
                                    result[6],
                                    result[7],
                                    frames,
                                    len(data),
                                    round(cpu, 3),
                                    *result[8:11],
                                ],
                            )
                        )


with open(os.environ["CSV"], "w") as file:
    wr = csv.DictWriter(file, fieldnames=fields)
    wr.writeheader()
    for row in run(PATH):
        wr.writerow(row)
        file.flush()
r = list(csv.DictReader(open(os.environ["CSV"])))
for mode in ["sync", "write"]:
    for shape in ["1x16", "4x1", "4x16", "4x1read"]:
        values = {
            pol: {
                k: round(
                    statistics.median(
                        float(x[k])
                        for x in r
                        if x["policy"] == pol
                        and x["mode"] == mode
                        and x["shape"] == shape
                    ),
                    2,
                )
                for k in ["qps", "p99_us", "cpu_us", "read_p99_us", "pss_kib"]
            }
            for pol in ["strict", "early"]
        }
        print(mode, shape, values)
