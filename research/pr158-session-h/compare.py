"""Report paired percent changes, wins and within-round absolute values. No sample selection."""
import collections, json, statistics, sys
src,base,alt,*detail=sys.argv[1:]
rows=collections.defaultdict(dict)
for x in map(json.loads,open(src)):
    if x['arm'] not in (base,alt):continue
    k=(x.get('layer','tcp'),x['op'],x['n'],x.get('p',64),x.get('size',64))
    ix=(x['r'],x['arm'])
    assert ix not in rows[k]
    rows[k][ix]=x
assert rows
for k,block in sorted(rows.items()):
    ids=sorted(set(r for r,a in block))
    pairs=[(block[i,base],block[i,alt]) for i in ids]
    print(*k,end='  ')
    for field in ['qps','cpu','p99' if k[0]=='tcp' else 'p99max64','pss']:
        ratios=[(b[field]/a[field]-1)*100 for a,b in pairs]
        print('%+.2f%%(%d/%d)'%(statistics.median(ratios),sum((x>0 if field=='qps' else x<0) for x in ratios),len(ids)),end=' ')
    print()
    for f in detail:
        print(f,' '.join('%s/%s'%(a[f],b[f]) for a,b in pairs))
