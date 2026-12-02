"""Independently verify the bounded control and synchronisation receipts without reruns."""
import ast
import json
from pathlib import Path
import re
import sys
import zipfile

root=Path(sys.argv[1])
def rows(file):
    return [json.loads(line) for line in (root/"local"/file).read_text().splitlines()]
native=rows("native-controls.jsonl")
assert len(native)==6 and len({(r["rep"],r["mode"]) for r in native})==6
for r in native:
    mode=r["mode"]
    assert r["exit"]==0 and not r["stderr"]
    text=r["stdout"]
    match=re.search(r'^held (\[.*?\]) prior_to_release (\[.*?\]) observed_ns (\d+)\nafter_release (\[.*?\])$',text,re.M)
    assert match
    tasks,early,later=(set(ast.literal_eval(match[k])) for k in (1,2,4))
    assert int(match[3])>=100_000_000 and not early & later and early | later == tasks
    if mode=="readwrite":
        assert tasks=={"read","write"} and early=={"read"} and "initial_read_completed 1" in text
    elif mode=="maintenance":
        assert tasks=={"checkpoint"} and not early
    else:
        assert mode=="checkpoint" and tasks=={"read","write","barrier"} and not early
        assert "coexist 21109128 21110784 4200350 4202496" in text
    assert re.search(r'^final (?:\d+ ){5}1024$',text,re.M)
service=rows("service-controls.jsonl")
assert len(service)==4 and len({(r["rep"],r["operation"]) for r in service})==4
for r in service:
    assert not r["owner_readable"] and not r["peer_readable"] and r["held_probe_ns"]>=100_000_000
    assert r["after_release"]==["OK","PONG","OK"] and r["explicit_final_sync"] and r["process_reopen_verified"]==2
for mode,fd_count in (("before",2),("direct",1)):
    r=json.loads((root/"local"/(mode+"-sync.json")).read_text())
    entries=r["rows"]
    assert all(entry[1]=="0" for entry in entries)
    ops=[e[0] for e in entries]
    assert (ops.count("fdatasync"),ops.count("fsync"),ops.count("rename"))==(fd_count,20,1)
    i=ops.index("rename")
    assert ops[i-1:i+2]==["fsync","rename","fsync"] and entries[i-1][3].endswith("/checkpoint.tmp") and entries[i+1][3].endswith("/db")
with zipfile.ZipFile(root/"primary-raw.zip") as z:
    trace=z.read("write-sync.trace").decode()
    fd=[line for line in trace.splitlines() if 'fdatasync(' in line]
    assert len(fd)==2 and all('/db/state.wal>' in line and '= 0' in line for line in fd)
    assert len([line for line in trace.splitlines() if ' fsync(' in line])==16
with zipfile.ZipFile(root/"source-raw.zip") as z:
    r=json.loads(z.read("source-audit.json"))
    assert all(x["passed"] for x in r["manifest"].values())
    assert all(v["byte_equal"] or v.get("pre_test_module_identical") or v.get("whitespace_stripped_equal") for v in r["files"].values())
print("6 native, 4 two-connection, 2 checkpoint syscall, 1 original-ELF trace and authenticated source receipts verified")
