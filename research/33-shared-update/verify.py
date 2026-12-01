"""Validate the frozen routes, interval sample counts, aggregates and delivered file hashes."""
import csv
import hashlib
import json
from pathlib import Path
import tarfile

root = Path(__file__).resolve().parent
manifest = root / "SHA256SUMS"
for line in manifest.read_text().splitlines():
    digest, name = line.split("  ",1)
    assert hashlib.sha256((root / name).read_bytes()).hexdigest() == digest, name

for name, expected in (("four-vcpu",6), ("one-vcpu",3)):
    p = root / "probe" / name
    def rows(f):
        with (p / f).open() as stream:
            return list(csv.DictReader(stream))
    runs = rows("runs.csv")
    assert len(runs) == len(rows("trials.csv")) == expected * 12
    routes = rows("routes.csv")
    for rep in range(expected):
        bound = [r for r in routes if int(r["rep"])==rep]
        assert sorted(int(r["shard"]) for r in bound) == [17,85,150,229]
        for field in ("lock_address","value_address"):
            assert len({int(r[field])//64 for r in bound}) == 4
        cells = [r for r in runs if int(r["rep"]) == rep]
        assert len({(r["layout"],r["operation"],r["mode"]) for r in cells}) == 12
        with tarfile.open(p / f"samples-{rep}.tar.xz", "r:xz") as samples:
            assert len(samples.getmembers()) == 8
            for r in cells:
                calls = int(r["calls"])
                assert int(r["final_per_key"]) == 17 + (calls//4 if r["operation"]=="inc" else 0)
                assert int(r["rss_kib"]) >= int(r["pss_kib"]) > 0
                if r["mode"] != "0":
                    key = f'{rep}-{r["layout"]}-{r["operation"]}-{r["mode"]}.bin'
                    assert samples.getmember(key).size == 25*calls//64
print("All SHA-256 entries and probe route, interval, endpoint, and sample-count checks passed.")
with tarfile.open(root / "routing/raw.tar.xz", "r:xz") as a:
    cmds = [json.loads(line) for line in a.extractfile("commands.jsonl")]
    assert len(cmds)==44 and len({c["artifact"] for c in cmds})==44
    count, total = 0, 0
    for c in cmds:
        rows=[json.loads(line) for line in a.extractfile(c["artifact"])]
        assert len(rows)==6
        for row in rows:
            active, routes = row["active_keys_u64"],row["key_shards"]
            assert len(set(active))==16 and len(set(routes))==(1 if row["case"].startswith("one-") else 4)
            assert row["per_key_final"]==row["calls"]//16
            if row["mode"]=="audit" and row["layout"]!="shared":
                assert row["exact_key_owner_changes"]==0
            count+=1; total+=row["calls"]
    assert (count,total)==(264,209190912)
print("All 264 routing treatments and 44 process receipts passed.")
from collections import Counter
with tarfile.open(root / "split/raw.tar.xz", "r:xz") as a:
    count=total=0
    assert len(a.getnames())==13
    for member in a.getnames():
        rows=[json.loads(line) for line in a.extractfile(member)]
        first=rows[0]
        assert len(rows)==8 and len(set(first["all_keys"]))==80
        assert all(sorted(Counter(ids).values())==[4]*20 for ids in first["all_shards"])
        lookup={k:(i,j) for k,i,j in zip(first["all_keys"], *first["all_shards"],strict=True)}
        for cohort in (0,1):
            active={tuple(r["active_keys"]) for r in rows if r["set"]==cohort}
            assert len(active)==1 and len(set(next(iter(active))))==16
        for r in rows:
            assert r["key_shards"]==[lookup[k][r["table"]] for k in r["active_keys"]]
            assert len(set(r["key_shards"]))==r["width"]
            assert r["per_key_final"]==r["calls"]//16
            if r["mode"]=="audit" and r["layout"]=="private":
                assert r["exact_key_owner_changes"]==0
            count+=1; total+=r["calls"]
    assert (count,total)==(104,202375168)
print("Both crossover tables, reciprocal keys, 104 treatments and all 13 processes passed.")
