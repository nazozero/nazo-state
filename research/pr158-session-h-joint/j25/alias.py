"""Check the original session and pace launchers without executing a workload."""
import ast, hashlib
from pathlib import Path
links={v:k for k,v in (row.split('  ',1) for row in Path('out/links.txt').read_text().splitlines())}
def verified(path):
    v=hashlib.sha256(Path(path).read_bytes()).hexdigest()
    assert links[path]==v
    return v
for name in ('session_panel.py','pace-panel.py'):
    print(name,verified(name))
    tree=ast.parse(Path(name).read_text())
    call=next(n for n in tree.body if isinstance(n,ast.FunctionDef) and n.name=='call')
    launch,=[n for n in ast.walk(call) if isinstance(n,ast.Call) and ast.unparse(n.func)=='sp.Popen']
    assert launch.args[0].elts[0].id=='b'
    assert all(isinstance(n,ast.Assign) for n in call.body[:4])
    for n in [*call.body[:4],launch]:print(n.lineno,ast.unparse(n).split(', env=')[0][:120])
    dest=[]
    for arm in ['anchor','self','solo']:
        ns={'arm':arm}
        exec(compile(ast.Module(body=call.body[:4],type_ignores=[]),name,'exec'),{'__builtins__':{}},ns)
        dest.append((ns['b'],ns['copt'],verified(ns['b'])))
        print(arm,*dest[-1])
    assert dest[0]==dest[1] and dest[1][2]!=dest[2][2]
print('verified, no processes launched')
