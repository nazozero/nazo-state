from pathlib import Path
import re,json
rows=[]
for mode in ['full','reuse']:
    within=None;step=0
    for l in Path('final/diag-'+mode+'.strace').read_text().splitlines():
        if '"SAVE_START_' in l:
            assert within is None;within={'mode':mode,'point':step,'archive_syncs':0,'archive_links':0,'archive_renames':0,'archive_unlinks':0}
        elif '"SAVE_END_' in l:
            assert within is not None;rows.append(within);within=None;step+=1
        elif within and re.search(r'/archive(?:[/">])',l):
            for field,pattern in [('archive_syncs',r'\b(?:fsync|fdatasync)\('),('archive_links',r'\b(?:link|linkat)\('),('archive_renames',r'\b(?:rename|renameat|renameat2)\('),('archive_unlinks',r'\b(?:unlink|unlinkat)\(')]:
                if re.search(pattern,l):within[field]+=1
    assert step==5
Path('final/sync-diag.json').write_text(json.dumps(rows,indent=2)+'\n')
for a in rows:print(a)
