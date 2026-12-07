from pathlib import Path
import re, shutil, subprocess, sys
p=Path(sys.argv[1]).resolve()
src=Path(__file__).resolve().parent
build=p/"build.py"
for arm,crate,package,features,single in (
    ("domain-nazo",p/"reserve-base","nazo-state","fixed-clock",p/"sync.rs"),
    ("domain-kevy",Path(sys.argv[2]).resolve()/"kevy","paired-kevy","",p/"sync-kevy.rs")):
    s=single.read_text()
    if 'include!("kevy-sync-common.rs");' in s:
        s=s.replace('include!("kevy-sync-common.rs");',(p/"kevy-sync-common.rs").read_text())
    s=s.replace('struct Backend(', 'pub(super) struct Backend(')
    s=re.sub(r'(?m)^(\s*)fn (\w+)\(',r'\1pub(super) fn \2(',s)
    wrapped=p/(arm+".rs")
    wrapped.write_text('mod inner {\n'+s+'\n}\n'+(src/"domains.rs").read_text())
    subprocess.run([sys.executable,str(build),str(crate),str(wrapped),str(p/arm),
                    "--target-dir",str(p/("target-"+arm)),"--package",package,"--features",features],check=True)
