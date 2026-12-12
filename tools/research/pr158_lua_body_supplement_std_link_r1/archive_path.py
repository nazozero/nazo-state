import json, os, sys
from pathlib import Path
root=Path(sys.argv[1]).resolve()
receipt=root/'link.json'
if not receipt.is_file():
    raise SystemExit('link receipt was not created')
value=json.loads(receipt.read_text())
path=root if value.get('raw_quiescent') is True else receipt
with open(os.environ['GITHUB_OUTPUT'],'a') as out:
    out.write('path='+str(path)+'\n')
print(json.dumps({k:value.get(k) for k in ('complete','failure','raw_quiescent','compiler_invocations','client_executed','product_builds_executed','binary')},sort_keys=True))
