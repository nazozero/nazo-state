import json,sys
from pathlib import Path
def fingerprint(root):
    file,=Path(root).glob("nazo-state/*/fingerprint/lib-nazo_state.json")
    row=json.loads(file.read_bytes())
    print(file.parent.parent.name,row['profile'],row['features'],row['rustflags'])
    return row
x=fingerprint('../acc28/local/target-builtin/release/build')
y=fingerprint(sys.argv[1])
for k in ['rustc','profile','features','rustflags','target']:assert x[k]==y[k],k
print('same deps',x['deps']==y['deps'])
