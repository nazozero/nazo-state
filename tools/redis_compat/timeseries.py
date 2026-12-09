"""Compare RESP2/RESP3 to the release TimeSeries module and check Sync reopen."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference
from streams import server
from timeseries_cases import cases
from wire import Connection


def info_fields(reply):
    tag, contents = reply
    pairs = contents if tag == "%" else zip(contents[::2], contents[1::2])
    return {key[1]: value for key, value in pairs}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    for arg in ("redis-server", "modules", "nazo-server"):
        ap.add_argument("--" + arg, required=True, type=lambda p: Path(p).resolve())
    args = ap.parse_args()
    failures = []
    with reference(args, "distribution") as rp, TemporaryDirectory() as tmp:
        directory = Path(tmp)
        with server(args.nazo_server, directory, "sync-group") as np:
            for ver in (2, 3):
                matched = 0
                with closing(Connection(rp, ver)) as a, closing(Connection(np, ver)) as b:
                    for _, command in cases(ver):
                        expected, actual = a.request(*command), b.request(*command)
                        if expected != actual:
                            failures.append([ver, command, expected, actual])
                        else:
                            matched += 1
                    for series in ("a","compact","daily","peak"):
                        command = ["TS.INFO", f"ts{ver}/{series}"]
                        expected, actual = info_fields(a.request(*command)), info_fields(b.request(*command))
                        assert expected.keys() == actual.keys()
                        for field in sorted(expected):
                            if field == "memoryUsage":
                                # Each implementation returns the physical size of its own representation.
                                assert expected[field][0] == actual[field][0] == ":"
                                assert min(int(expected[field][1]), int(actual[field][1])) > 0
                                continue
                            if expected[field] == actual[field]:
                                matched += 1
                            else:
                                failures.append([ver, command + [field], expected[field], actual[field]])
                    print(json.dumps({"resp":ver,"matched":matched,"differences":sum(f[0]==ver for f in failures)}))
        with server(args.nazo_server, directory, "sync-group") as np:
            for ver in (2,3):
                with closing(Connection(rp, ver)) as a, closing(Connection(np, ver)) as b:
                    for cmd in [["TS.RANGE", f"ts{ver}/a","-","+"],["TS.MGET","WITHLABELS","FILTER",f"sensor{ver}=active"],["TS.GET",f"ts{ver}/daily","LATEST"],["TS.ADD",f"ts{ver}/compact",40,9],["TS.RANGE",f"ts{ver}/daily","-","+","LATEST"],["TS.GET",f"ts{ver}/peak","LATEST"]]:
                        ref, val = a.request(*cmd), b.request(*cmd)
                        if ref != val:
                            failures.append(["sync-reopen", cmd, ref, val])
    print(json.dumps({"sync_reopen_checks":12,"differences":len(failures)}))
    for row in failures:
        print(json.dumps(row))
    raise SystemExit(bool(failures))


if __name__ == "__main__":
    main()
