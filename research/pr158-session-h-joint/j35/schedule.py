"""Reuse unchanged J33 clients, with a second copy enabling the service's ordinary LRU mode."""
from pathlib import Path
import random,json
root=Path('../joint33')
s=(root/'wire.py').read_text()
assert s.count("['anchor','self','local']")==1
s=s.replace("['anchor','self','local']","['anchor','self','local','pr']").replace('3 if c[0]', '4 if c[0]').replace("!='limitset' else []),4 if c[0]=='limitset' else 4","!='limitset' else []),4 if c[0]=='limitset' else 5")
assert 'else 5) for c in cells' in s
Path('bench/wire.py').write_text(s)
raw=(root/'embedded.rs').read_text()
init='    let store = ByteStore::new(256);'
assert raw.count(init)==1
Path('on/embedded.rs').write_text(raw.replace(init,init+'''
    store.configure_access(nazo_state::AccessConfig{
        mode:nazo_state::AccessMode::Lru, ..Default::default()
    }).unwrap();'''))
for phase in ('off','on'):
    rows=[(op,4,64) for op in ('set','get','mix','varset')]+[('varset',1,64),('varset',4,4096)]
    if phase=='off':rows += [('get',4,4096),('mget',4,64),('set',1,64)]
    else: rows += [('varset',4,16),('varset',4,80),('set',1,64)]
    arms=['anchor','self','local']+(['base','pr'] if phase=='off' else [])
    rng=random.Random(351613)
    with open(phase+'/out/plan.txt','w') as out:
        for r in range(6):
            if not r%2:orders={c:rng.sample(arms,len(arms)) for c in rows}
            for c in rng.sample(rows,len(rows)):
                op,n,size=c
                cell=dict(surface='native',op=op,n=n,size=size,batches=32768 if size>100 else 262144)
                for a in orders[c] if not r%2 else orders[c][::-1]:
                    print(json.dumps(dict(arm=a,r=r,cell=cell,phase=phase),separators=(',',':')),file=out)
