#!/usr/bin/env python3
"""Descriptive paired process repetitions; no tail quantile from four restarts."""
import collections
import json
import pathlib
import statistics
import sys


def main():
    rows = [json.loads(s) for s in pathlib.Path(sys.argv[1]).read_text().splitlines()]
    meta = rows.pop(0)["environment"]
    groups = collections.defaultdict(list)
    for r in rows:
        assert r["verified_keys"] == meta["keys"] and r["ack"] == "complete"
        assert r["checked_absent"] == r["keys"]//4+1 and r["checked_live"] == 3*r["keys"]//4
        assert r["outage_ns"] == r["intentional_ttl_wait_ns"]+r["spawn_to_verified_reply_ns"]
        assert r["spawn_to_verified_reply_ns"] >= r["open_ns"]+r["oracle_ns"]+r["first_get_ns"]
        groups[(r["engine"],r["history_rounds"],r["compact"])].append(r)
    assert len(groups)==6
    result=[]
    for (engine,h,c), group in sorted(groups.items()):
        assert sorted(r["rep"] for r in group)==list(range(meta["pairs"]))
        out={"engine":engine,"history_rounds":h,"compact":c,"n":len(group)}
        for k in ("spawn_to_verified_reply_ns","outage_ns","open_ns","oracle_ns","first_get_ns",
                  "compact_ns","process_cpu_to_reply_sample_ns","bytes","Pss_kib","Rss_kib"):
            vals=[r[k] for r in group]
            out[k]={"median":statistics.median(vals),"min":min(vals),"max":max(vals)}
        result.append(out)
    print(json.dumps(result,indent=2))


if __name__=="__main__":
    main()
