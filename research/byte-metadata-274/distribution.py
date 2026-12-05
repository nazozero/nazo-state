import itertools,bisect,json
mask=(1<<64)-1
cdf=list(itertools.accumulate(i**(-.99) for i in range(1,8193)))
cdf=[v/cdf[-1] for v in cdf]
for seed in (881733,881734,881735):
 rows=[0]*8192
 for i in range(4):
  s=seed ^ (((i+1)*0xf109e8acd84b780a)&mask)
  for j in range(16384):
   s=(s+0x9e3779b97f4a7c15)&mask
   z=((s^(s>>30))*0xbf58476d1ce4e5b9)&mask
   z=((z^(z>>27))*0x94d049bb133111eb)&mask
   z^=z>>31
   rows[min(8191,bisect.bisect_left(cdf,(z>>11)/2**53))]+=1
 print(json.dumps(dict(seed=seed,total=sum(rows),maximum=max(rows),keys_over_99=sum(v>=100 for v in rows),writes_after_99=sum(max(0,v-99) for v in rows),writes_after_9999=sum(max(0,v-9999) for v in rows))))

