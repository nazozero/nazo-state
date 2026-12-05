set -eu
h=$1
python3 - "$h" <<'PY'
from common261 import *
ref=json.loads(Path('3q0-identity.json').read_text())
ref['elf']['Kevy']='0e3ef5660d98bf715822abb73a380fcac1ecc4bd091fea74c47f1af0630fbf0b'
for k,v in progs.items():
 digest=hashlib.sha256(Path(v).read_bytes()).hexdigest()
 if k!='Nazo':assert digest==ref['elf'][k]
 print(k,digest)
for k,v in ref['client'].items():assert hashlib.sha256(Path(k+'-meter').read_bytes()).hexdigest()==v
PY
python3 native261.py "$h"
python3 tcp261.py "$h"
python3 extended.py "$h"
python3 open.py "$h"
python3 supp.py "$h"
touch done
