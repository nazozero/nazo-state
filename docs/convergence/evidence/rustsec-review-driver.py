from pathlib import Path
import argparse, datetime, hashlib, json, subprocess, tomllib

parser=argparse.ArgumentParser(description='Source-bound RustSec package/version range review; not cargo-audit.')
parser.add_argument('--database', type=Path, required=True)
parser.add_argument('--before-lock', type=Path, required=True)
parser.add_argument('--after-lock', type=Path, required=True)
parser.add_argument('--matcher', type=Path, required=True)
parser.add_argument('--matcher-source', type=Path, required=True)
parser.add_argument('--output-dir', type=Path, required=True)
args=parser.parse_args()
DB=args.database
CHECKER=args.matcher
old=args.before_lock
new=args.after_lock
output_dir=args.output_dir
output_dir.mkdir(parents=True,exist_ok=True)
def digest(p): return hashlib.sha256(p.read_bytes()).hexdigest()
def command(args,cwd=None): return subprocess.check_output(args,cwd=cwd,text=True).strip()
packages={label:tomllib.loads(path.read_text())['package'] for label,path in [('before',old),('after',new)]}
names={p['name'] for group in packages.values() for p in group if p.get('source')}
advisories=[]
scanned=0
for path in sorted((DB/'crates').glob('*/*.md')):
    scanned+=1
    text=path.read_text()
    front=text.split('```toml',1)[1].split('```',1)[0]
    data=tomllib.loads(front)
    if data['advisory']['package'] in names:
        advisories.append({'path':str(path.relative_to(DB)),'sha256':digest(path),'data':data})
queries=[]
matching=[]
for label,group in packages.items():
    for package in group:
        for advisory in advisories:
            data=advisory['data']; a=data['advisory']
            if not package.get('source') or package['name']!=a['package']: continue
            item={'snapshot':label,'package':package['name'],'version':package['version'],
                  'id':a['id'],'withdrawn':a.get('withdrawn'),'informational':a.get('informational'),
                  'patched':data['versions'].get('patched',[]),'unaffected':data['versions'].get('unaffected',[]),
                  'affected_functions':data.get('affected',{}).get('functions',{}),
                  'requirements':[],'advisory_path':advisory['path'],'advisory_sha256':advisory['sha256']}
            for category in ['patched','unaffected']:
                for req in item[category]:
                    index=len(queries);queries.append(f'{index}\t{package["version"]}\t{req}')
                    item['requirements'].append({'category':category,'requirement':req,'query':index})
            for function,requirements in item['affected_functions'].items():
                for req in requirements:
                    index=len(queries);queries.append(f'{index}\t{package["version"]}\t{req}')
                    item['requirements'].append({'category':'function','function':function,'requirement':req,'query':index})
            matching.append(item)
answers={}
if queries:
    result=subprocess.run([str(CHECKER)],input='\n'.join(queries)+'\n',capture_output=True,text=True,check=True)
    (output_dir/'rustsec-queries.tsv').write_text('\n'.join(queries)+'\n')
    (output_dir/'rustsec-answers.tsv').write_text(result.stdout)
    for line in result.stdout.splitlines():
        idx,value=line.split('\t');answers[int(idx)]=value=='true'
    assert len(answers)==len(queries)
for item in matching:
    for req in item['requirements']: req['matches']=answers[req.pop('query')]
    covered=any(q['matches'] for q in item['requirements'] if q['category'] in ['patched','unaffected'])
    item['active_package_version_match']=not covered and not item['withdrawn']
    item['function_version_matches']=sorted({q['function'] for q in item['requirements'] if q['category']=='function' and q['matches']})
    item['reachability']='not established by this lockfile/range review'
summary={}
for label in packages:
    rows=[x for x in matching if x['snapshot']==label]
    active=[x for x in rows if x['active_package_version_match']]
    summary[label]={'locked_registry_packages':sum(bool(p.get('source')) for p in packages[label]),
                    'package_advisory_pairs':len(rows),'active_package_version_matches':len(active),
                    'active_ids':sorted(x['id'] for x in active),
                    'withdrawn_pairs':sum(bool(x['withdrawn']) for x in rows),
                    'patched_or_unaffected_pairs':sum(not x['active_package_version_match'] and not x['withdrawn'] for x in rows)}
before={(p['name'],p['version']) for p in packages['before']}
after={(p['name'],p['version']) for p in packages['after']}
output={'timestamp_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),
    'database':{'url':'https://github.com/RustSec/advisory-db','head':command(['git','rev-parse','HEAD'],DB),
                'commit_date':command(['git','show','-s','--format=%cI','HEAD'],DB),
                'clean':command(['git','status','--porcelain'],DB)=='','crate_advisory_files_scanned':scanned},
    'matcher':{'implementation':'Rust semver::VersionReq::matches','semver_version':'1.0.28',
               'source_sha256':digest(args.matcher_source),'queries':len(queries),
               'driver_sha256':digest(Path(__file__)),
               'query_sha256':digest(output_dir/'rustsec-queries.tsv'),
               'answer_sha256':digest(output_dir/'rustsec-answers.tsv'),
               'query_scope':'all patched, unaffected and affected.functions requirements for matching package names'},
    'locks':{label:{'path':str(path),'sha256':digest(path)} for label,path in [('before',old),('after',new)]},
    'lock_packages':{label:[{'name':p['name'],'version':p['version'],'source':p.get('source'),
                             'checksum':p.get('checksum'),
                             'package_name_advisories':sorted(a['data']['advisory']['id'] for a in advisories
                                                             if a['data']['advisory']['package']==p['name'])}
                            for p in group if p.get('source')] for label,group in packages.items()},
    'summary':summary,'removed_packages':[{'name':n,'version':v} for n,v in sorted(before-after)],
    'added_packages':[{'name':n,'version':v} for n,v in sorted(after-before)],
    'advisory_metadata':advisories,'matches':matching,
    'limitations':['Not cargo-audit output; this is an independent RustSec lockfile and semver range review.',
    'Crates.io yanked status, registry provenance/signatures, malicious package content and non-Rust system dependencies were not checked.',
    'No dynamic exploit or reachability proof; affected.functions ranges are recorded separately and do not suppress package-level matches.',
    'Target and feature graph examined separately; lockfile matching conservatively includes target-specific dependencies.',
    'Does not establish absence of undisclosed vulnerabilities or advisories after the fixed database revision.']}
out=output_dir/'rustsec-lock-review.json'
out.write_text(json.dumps(output,indent=2,default=str)+'\n')
print(json.dumps({'file':str(out),'database':output['database'],'summary':summary,'removed':output['removed_packages'],'added':output['added_packages']},indent=2))
