"""Test only the two four-writer cells with the same seeds, volume and final barrier."""
from pathlib import Path
p=Path(__file__).resolve().parent
t=(p/"panel.py").read_text()
lo=t.index("arms = "); hi=t.index("with (root /",lo)
t=t[:lo]+'''arms = {"batch": root/"batch", "ready": root/"ready", "kevy": ref/"aof_fence"}
ident = {arm: hashlib.sha256(path.read_bytes()).hexdigest() for arm,path in arms.items()}
orders = [("batch","ready","kevy"),("ready","kevy","batch"),("kevy","batch","ready"),
          ("kevy","ready","batch"),("ready","batch","kevy"),("batch","kevy","ready")]
'''+t[hi:]
t=t.replace('root / (host+".jsonl")','root / ("ready-"+host+".jsonl")').replace('BYTE_PUT=arm','BYTE_PUT="bulk"')
t=t.replace('for threads in (1,4):','for threads in (4,):')
t=t.replace('orders[(pair+offset+int(timed))%4]', 'orders[(pair+offset*2+int(timed))%6]')
exec(compile(t,str(p/"panel.py"),"exec"),{"__file__":str(p/"panel.py"),"__name__":"__main__"})
