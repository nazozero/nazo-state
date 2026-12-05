import sys,hashlib,pathlib,gzip,csv,json
p=pathlib.Path(__file__).parent;stage=sys.argv[1];q=p/stage;ref=p/'tenth';archive=pathlib.Path(sys.argv[2]);same='45774879b0ec24a94804778b40032284f65e8c36c08ca796f7f7fd4d6ef7a1f9'
for i in range(4):
 for h in ('gb1','bfk'):
  for role in ('embedded','embedded-confirm'):
   name=f'{h}-{role}-block{i}.jsonl.gz'
   assert (q/'raw'/name).read_bytes()==(ref/'raw'/name).read_bytes()
  assert (same+'  abi') in (q/'raw'/f'block{i}-{h}-elf.sha').read_text()
rows=list(csv.DictReader((q/'pairs.csv').open()))
for x in rows:x['measurement_source']='d47159c identical native ELF' if x['panel']=='embedded' else stage+' service cohort'
for name,data in [('pairs.csv',rows),('absolute.csv',list(csv.DictReader((q/'absolute.csv').open())))]:
 for x in data:x['measurement_source']='d47159c identical native ELF' if x['panel']=='embedded' else stage+' service cohort'
 with (q/name).open('w',newline='') as f:
  w=csv.DictWriter(f,data[0].keys(),lineterminator='\n');w.writeheader();w.writerows(data)
n=sum(x['panel']=='embedded' for x in rows)
print(len(rows),n,len(rows)-n)
table=q/'TABLES.md';msg=f'本表包含同一嵌入式 ELF 的完整 {n:,} 对历史实测和最终服务 ELF 的 {len(rows)-n:,} 对新实测。已逐字节核对全部嵌入式原始收据。'
with table.open('a',encoding='utf-8') as f:f.write('\n'+msg+'\n')
