"""Record the exact files and their linked .text sections, without running a workload."""
from pathlib import Path
import hashlib,json,re,subprocess,sys,tempfile
def digest(p):
    with open(p,'rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
result={}
with tempfile.TemporaryDirectory() as tmp:
    for arg in sys.argv[1:]:
        label,path=arg.split('=',1)
        target=Path(tmp)/'section'
        subprocess.run(['objcopy','-O','binary','--only-section=.text',path,target],check=True)
        notes=subprocess.check_output(['readelf','-n',path],text=True)
        result[label]=dict(elf=digest(path),build_id=re.search(r'Build ID: (\w+)',notes)[1],text=digest(target),text_bytes=target.stat().st_size)
print(json.dumps(result,indent=2))
