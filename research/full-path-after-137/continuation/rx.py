"""Run the speculative receive-boundary experiment on real Linux loopback sockets."""
import csv
import hashlib
import json
from pathlib import Path
import os
import subprocess
import sys
import tempfile

FROZEN = "dbfa80008352e31cea75b6faea7345abd93a4205"
EXPECTED = {"src": "a2f45bbe2aaf0eef91b75664bec67f3b0ba97cad", "crates": "23f848a6bd1bb159a4cc4d18b0e572b9f6ddd66d"}
repo = Path(subprocess.check_output(["git","rev-parse","--show-toplevel"],text=True).strip())
out = Path(sys.argv[1]).resolve()
out.mkdir(parents=True, exist_ok=True)
here = Path(__file__).resolve().parent
harness = (here/"rx-harness.inc").read_bytes()
identity = {"ref": FROZEN, "trees":{}, "harness_sha256":hashlib.sha256(harness).hexdigest(),
            "rustc":subprocess.check_output(["rustc","-Vv"],text=True), "arms":{}}
for tree, sha in EXPECTED.items():
    value=subprocess.check_output(["git","rev-parse",FROZEN+":"+tree],cwd=repo,text=True).strip()
    assert value==sha
    identity["trees"][tree]=value

def replace(path, find, text):
    src=path.read_text()
    assert src.count(find)==1
    path.write_text(src.replace(find,text+find))

records=[]
with tempfile.TemporaryDirectory() as tmp:
    tmp=Path(tmp)
    for arm in ("frozen","cap-to-existing"):
        tree=tmp/arm
        tree.mkdir()
        with subprocess.Popen(["git","archive",FROZEN,"src","crates","Cargo.toml","Cargo.lock","README.md"],cwd=repo,stdout=subprocess.PIPE) as archive:
            subprocess.run(["tar","xf","-","-C",tree],stdin=archive.stdout,check=True)
            assert archive.wait()==0
        code=tree/"crates/nazo-state-server/src"
        main=code/"main.rs"
        resp=code/"resp.rs"
        if arm == "cap-to-existing":
            replace(main, "        if len == end {", """        let cap = self.rx.capacity();
        let end = if end > cap && cap >= len + RECEIVE && self.decoder.final_bulk_fits(cap) {
            cap
        } else {
            end
        };
""")
            replace(resp, "    pub fn command<'a>", """    pub fn final_bulk_fits(&self, cap: usize) -> bool {
        self.filled + 1 == self.argc && self.bulk.is_some_and(|bulk| self.cursor + bulk + 2 <= cap)
    }

""")
        identity["arms"][arm]={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in (main,resp)}
        with main.open("ab") as handle:
            handle.write(harness)
        env=os.environ|{"CARGO_TARGET_DIR":str(tmp/(arm+"-build")), "CARGO_INCREMENTAL":"0", "CARGO_PROFILE_TEST_DEBUG":"0"}
        build=subprocess.run(["cargo","test","--locked","-p","nazo-state-server","--bin","nazo-state-server",
                              "--no-run","--message-format=json"],cwd=tree,env=env,capture_output=True,text=True)
        (out/(arm+"-build.log")).write_text(build.stderr)
        build.check_returncode()
        artifacts=[json.loads(line) for line in build.stdout.splitlines()]
        bins=[Path(a["executable"]) for a in artifacts if a.get("reason")=="compiler-artifact" and a.get("executable") and a["target"]["name"]=="nazo-state-server"]
        assert len(bins)==1
        identity["arms"][arm]["test_elf_sha256"]=hashlib.sha256(bins[0].read_bytes()).hexdigest()
        with (out/(arm+".log")).open("w") as log:
            subprocess.run([bins[0],"receive_experiment::known_bulk_and_following_frame","--nocapture"],
                           cwd=tree,env=env,stdout=log,stderr=subprocess.STDOUT,check=True)
        rows=[line.split(",")[1:] for line in (out/(arm+".log")).read_text().splitlines() if line.startswith("RX,")]
        assert len(rows)==12
        records.extend([[arm,*map(int,row)] for row in rows])
(out/"identity.json").write_text(json.dumps(identity,indent=2)+"\n")
assert identity["arms"]["frozen"]["test_elf_sha256"]!=identity["arms"]["cap-to-existing"]["test_elf_sha256"]
with (out/"rx.csv").open("w", newline="") as handle:
    writer=csv.writer(handle)
    writer.writerow(["arm","starting_capacity","following_value_bytes","capacity_before_last_send","steps_until_drained","final_rx_capacity"])
    writer.writerows(records)
