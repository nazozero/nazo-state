"""Summarize equal-work paired TCP receipts. Standard output is a small review table."""
import sys,collections,json,statistics as st
rows=collections.defaultdict(dict)
for x in map(json.loads,open(sys.argv[1])):
    k=x['op'],x['n'],x['p'],x['size']
    arm=x['arm']
    assert (arm,x['r']) not in rows[k]
    rows[k][arm,x['r']]=x
def fmt(a):
    return f"{a:,}" if a.is_integer() else f"{a:,.1f}"
for k,values in sorted(rows.items()):
    names=list(dict.fromkeys(a for a,r in values))
    assert all((a,r) in values for a in names for r in range(6))
    assert len({v['work'] for v in values.values()})==1
    def col(a,key):
        return [values[a,r][key] for r in range(6)]
    def med(a,key):
        return st.median(col(a,key))
    def ratio(a,b,key):
        return (st.median(v/u for u,v in zip(col(a,key),col(b,key)))-1)*100
    print(*k,'qps cpu cli p99_us pss_KiB anon_KiB file_KiB | paired qps cpu p99 pss vs reference')
    ref='latest' if 'latest' in names else names[0]
    for name in names:
        print(name,fmt(med(name,'qps')),*['%.2f'%(med(name,key)/(1000 if key=='p99' else 1)) for key in ['cpu','cli','p99','pss','anon','file']], '|',*['%+.2f'%ratio(ref,name,key) for key in ['qps','cpu','p99','pss']])
