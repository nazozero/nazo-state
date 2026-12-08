"""Build both independent candidates and pinned reference under the same profile."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

parser=argparse.ArgumentParser()
parser.add_argument("main",type=Path)
parser.add_argument("output",type=Path)
parser.add_argument("--offline",action="store_true")
args=parser.parse_args()
pin="14851df222f968d3a28d2e65f2cdbf646b3de6f4"
main=args.main.resolve()
bench=Path(__file__).resolve().parent
candidate=bench.parent
output=args.output.resolve()
actual=subprocess.check_output(["git","-C",main,"rev-parse","HEAD"],text=True).strip()
if actual!=pin:
    raise ValueError(f"reference must be {pin}, got {actual}")
subprocess.run(["git","-C",main,"diff","--exit-code","HEAD","--","Cargo.toml","Cargo.lock","src","crates"],
               stdout=subprocess.DEVNULL,check=True)
output.mkdir(parents=True,exist_ok=True)
with tempfile.TemporaryDirectory() as temp:
    root=Path(temp)
    manifest=root/"Cargo.toml"
    manifest.write_text(f"""
[package]
name="paired-core-study"
version="0.0.0"
edition="2024"
[workspace]
[[bin]]
name="paired"
path={json.dumps(str(bench/"paired.rs"))}
[features]
baseline=["dep:nazo-state"]
candidate=["dep:nazo-core-candidate"]
pages=["candidate","nazo-core-candidate/hash-pages"]
packed=["candidate","nazo-core-candidate/packed-cells"]
preflush=["flat","nazo-core-candidate/preflush-cut"]
offset=["flat","nazo-core-candidate/offset-cut"]
extentoff=["extent","nazo-core-candidate/offset-cut"]
extentprep=["extent","nazo-core-candidate/preflush-cut"]
extent=["candidate","nazo-core-candidate/extent-cells"]
owned=["candidate","nazo-core-candidate/owned-root"]
flat=["candidate","nazo-core-candidate/flat-cells"]
grouped=["packed","nazo-core-candidate/group-sync"]
[dependencies]
nazo-state={{path={json.dumps(str(main))},features=["persistence"],optional=true}}
nazo-core-candidate={{path={json.dumps(str(candidate))},optional=true}}
[profile.release]
opt-level=3
codegen-units=8
lto=false
""")
    shutil.copy2(main/"Cargo.lock",root/"Cargo.lock")
    for feature,binary in [("baseline","base"),("candidate","radix"),("pages","pages"),("packed","packed"),("flat","flat"),("owned","owned"),("extent","extent"),("extentoff","extentoff"),("extentprep","extentprep"),("offset","offset"),("preflush","preflush"),("grouped","grouped")]:
        build=["cargo","build","--release","--manifest-path",str(manifest),"--features",feature,
               "--target-dir",str(root/"target")]
        if args.offline:
            build.append("--offline")
        subprocess.run(build,check=True)
        shutil.copy2(root/"target/release/paired",output/binary)
