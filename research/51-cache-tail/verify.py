"""Check the frozen files, sample populations and semantic gates without running performance tests."""
from pathlib import Path
import csv
import hashlib
import json


base=Path(__file__).resolve().parent
for line in (base/"SHA256SUMS").read_text().splitlines():
    digest,name=line.split("  ",1)
    assert hashlib.sha256((base/name).read_bytes()).hexdigest()==digest,name

def csv_rows(rel):
    with (base/rel).open(newline="") as f:
        return list(csv.DictReader(f))

def json_lines(path):
    return [json.loads(line) for line in path.read_text().splitlines()]

curves=[r for f in sorted((base/"evidence").glob("curves-*.jsonl")) for r in json_lines(f)]
assert (len(curves),sum(r["jobs"] for r in curves))==(444,153449472)
for r in curves:
    assert r["oracle_keys"]==(0 if r["engine"]=="noop" else r["keys"])
    assert r["verified_reopen"]==(r["mode"]=="sync")
    assert all(r[k]["n"]==r["jobs"] for k in ("api","e2e","pre_api","generator"))
    assert all((r[k]["p999_ns"] is None)==(r["jobs"]<100000) for k in ("api","e2e","pre_api","generator"))
sweep=csv_rows("evidence/sweep-witness.csv")
assert len(sweep)==96
assert all(r["examined"]==r["predicted_examined"] and int(r["next_examined"])==0 for r in sweep)
assert all(int(r["removed"])==(int(r["chosen"]) if r["mode"]=="expire" else 0) for r in sweep)
embedded=csv_rows("embedded/process.csv")
assert len(embedded)==65 and sum(int(r["expected_offered"]) for r in embedded)==8716200
assert all(r["semantic_checks_pass"].lower()=="true" and r["cpu_accounting_qualified"].lower()=="true" for r in embedded)
assert len(csv_rows("embedded/windows.csv"))==207
assert len(csv_rows("contention/results.csv"))==54
for engine in ("nazo","kevy"):
    a=json_lines(base/"sustained"/(engine+".jsonl"))
    assert len(a)==241
assert sum("spawn_to_verified_reply_ns" in row for file in ("results.jsonl", "scale.jsonl") for row in json_lines(base/"restart"/file))==36
assert len(json_lines(base/"restart/gate.jsonl"))==2
assert len(csv_rows("deployment/resp_results.csv"))==10 and len(csv_rows("deployment/resp_curve.csv"))==8
print("Content digests and recorded populations match. See each panel's oracle and quantile contract.")
