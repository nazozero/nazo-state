"""Reconstructed source/profile/panel contracts; no product execution."""
import hashlib,json,random,re,subprocess,tomllib

MAIN='6b95449d493b72690265a5ec23ec0c7dcad1bf8e'
API_BASE='3207c15d75d926846fde6d3e368d4de81a4dca3d'
CAPABILITIES={'lua','replication','cluster','sentinel','vector','timeseries','probabilistic','json','search'}
PROFILE='production-default-thinlto'
DRIVER_FLAGS=['--edition=2024','-C','opt-level=3','-C','lto=thin','-C','debuginfo=1','-C','codegen-units=1']
AA_LIMITS={'commands_per_second':(.05,.20),'cpu_ns':(.075,.25),'p99_us':(.15,.35),'clients_cpu_ns':(.075,.25),'total_cpu_ns':(.075,.25)}
AB_ALERTS={'commands_per_second':.05,'cpu_ns':.075,'p99_us':.15,'clients_cpu_ns':.075,'total_cpu_ns':.075}

def full_sha(value):
    if not isinstance(value,str) or not re.fullmatch('[0-9a-f]{40}',value):raise ValueError('complete lowercase 40-character commit SHA required')
    return value

def git(repo,*args):
    return subprocess.check_output(['git',*args],cwd=repo,text=True).strip()

def manifest(repo,sha,path):
    raw=subprocess.check_output(['git','show',sha+':'+path],cwd=repo)
    return tomllib.loads(raw.decode()),dict(path=path,blob=git(repo,'rev-parse',sha+':'+path),bytes=len(raw),sha256=hashlib.sha256(raw).hexdigest())

def local_closure(table,seeds):
    selected=set(seeds);todo=list(seeds)
    while todo:
        feature=todo.pop()
        if feature not in table:raise ValueError('undeclared local feature '+feature)
        for dep in table[feature]:
            if dep in table and dep not in selected:selected.add(dep);todo.append(dep)
    return selected

def feature_contract(core,service):
    sf=service.get('features',{});cf=core.get('features',{})
    public=local_closure(sf,['default'] if 'default' in sf else [])
    dependency=service['dependencies']['nazo-state']
    if not isinstance(dependency,dict):raise ValueError('explicit core dependency required')
    seeds=set(dependency.get('features',[]))
    if dependency.get('default-features',True) and 'default' in cf:seeds.add('default')
    for feature in public:
        for edge in sf[feature]:
            if edge.startswith('nazo-state/'):seeds.add(edge.split('/',1)[1])
            elif edge.startswith('nazo-state?/'):raise ValueError('optional core forwarding needs reviewed resolver contract')
    return dict(core=sorted(local_closure(cf,seeds)),server=sorted(public))

def source_contract(repo,sha,final=False,commands=False):
    full_sha(sha)
    if git(repo,'cat-file','-t',sha)!='commit':raise ValueError('source is not a commit')
    core,cr=manifest(repo,sha,'Cargo.toml');service,sr=manifest(repo,sha,'crates/nazo-state-server/Cargo.toml')
    profile=core.get('profile',{}).get('release',{})
    if profile!={'debug':1,'lto':'thin','codegen-units':1}:raise ValueError('checked-in default release profile changed')
    features=feature_contract(core,service)
    if final and not CAPABILITIES<=set(features['server']):raise ValueError('full default graph must enable all nine capabilities')
    if commands and not git(repo,'ls-tree','--name-only',sha,'crates/nazo-state-server/src/embedded.rs'):raise ValueError('source lacks real EmbeddedCommands API')
    return dict(sha=sha,tree=git(repo,'rev-parse',sha+'^{tree}'),manifests=[cr,sr],features=features,
                checked_in_release_profile=profile,default_capabilities=sorted(CAPABILITIES) if final else None)

def uses_commands(comparison):
    return comparison in ('pr-commands-request','paired-commands-request')

def surfaces_for(comparison):
    if comparison in ('main-native-tcp','paired-native-tcp'):return ('native','tcp')
    if uses_commands(comparison):return ('commands','request')
    raise ValueError('unknown comparison')

def panel(comparison,segment):
    surfaces=surfaces_for(comparison)
    if uses_commands(comparison):
        if segment!='api':raise ValueError('API comparison uses api segment')
        specs=[(s,m,'mixed50',32,16,64,1024) for s in surfaces for m in ('memory','write','sync')]
    elif segment=='large':
        specs=[(s,m,'mixed50',w,p,k,b) for s in surfaces for m,w,p,k,b in [('write',4096,16,64,2048),('sync',65536,1,16,4096)]]
    else:
        if segment not in ('memory','write','sync'):raise ValueError('Native/TCP segment required')
        specs=[(s,segment,w,32,16,64,1024) for s in surfaces for w in ('get','set','mixed20','mixed50','nx_fail','push','queue8')]
        if segment=='memory':specs += [(s,'memory','queue8192',32,16,64,1024) for s in surfaces]
        specs += [('tcp4',segment,w,64,16,1024,4096)
                  for w in ('get','set','mixed20','mixed50','nx_fail')]
    cells = [dict(id=f'{i+1:02}-{s}-{m}-{w}-v{width}-p{pipe}',surface=s,mode=m,workload=w,value_bytes=width,
        pipeline=pipe,keys=keys,key_bytes=8,max_wal_mib=4096,ms=1000 if m=='write' else 5000,
        max_ms=120000 if m=='sync' else 20000,min_batches=1000,tail_min_batches=10000,max_batches=100000000 if m=='memory' else 10000000)
        for i,(s,m,w,width,pipe,keys,budget) in enumerate(specs)]
    if not uses_commands(comparison) and segment=='memory':
        shared = dict(next(cell for cell in cells if cell['surface']=='tcp4' and cell['workload']=='get'))
        shared.update(id=f'{len(cells)+1:02}-tcp4-memory-shared-get-v64-p16',shared_reads=True)
        cells.append(shared)
    return cells

def balanced_schedule(cells):
    result=[]
    for phase,roles in [('aa',['baseline_a','baseline_b']),('ab',['baseline','candidate'])]:
        for block in range(4):
            order=list(enumerate(cells));random.Random(158+block).shuffle(order)
            for index,cell in order:
                pair=list(roles)
                if (block in (1,2)) != bool(index%2):pair.reverse()
                result += [dict(phase=phase,block=block,cell_id=cell['id'],role=role,
                                source='candidate' if role=='candidate' else 'baseline') for role in pair]
    return result

def make_plan(repo,candidate,comparison,segment,api_baseline=API_BASE,paired_baseline=None):
    surfaces_for(comparison);paired=comparison.startswith('paired-');commands=uses_commands(comparison)
    if paired:
        if paired_baseline is None:raise ValueError('explicit paired ancestor required')
        baseline=full_sha(paired_baseline)
    else:
        if paired_baseline is not None:raise ValueError('paired baseline cannot replace fixed comparison identity')
        if comparison=='pr-commands-request' and api_baseline!=API_BASE:raise ValueError('original PR API baseline is fixed; use paired-commands-request')
        baseline=MAIN if comparison=='main-native-tcp' else API_BASE
    sources=dict(baseline=source_contract(repo,baseline,final=paired,commands=commands),candidate=source_contract(repo,candidate,final=True,commands=commands))
    git(repo,'merge-base','--is-ancestor',MAIN,candidate)
    if paired:git(repo,'merge-base','--is-ancestor',baseline,candidate)
    if baseline==candidate:raise ValueError('A/B identities must differ; A/A reuses baseline ELF')
    cells=panel(comparison,segment)
    return dict(schema='pr158-global-default-v1-restored',profile=PROFILE,comparison=comparison,segment=segment,
        sources=sources,cells=cells,schedule=balanced_schedule(cells),aa_limits={k:list(v) for k,v in AA_LIMITS.items()},ab_review_alerts=AB_ALERTS,
        aa_memory='each process-group RSS/PSS pair within max(5%, 4096 KiB)',rows_if_all_eligible=len(cells)*16,pairs_per_phase=4,
        timing='Memory/Sync 5s; Write 1s; stop time checked before each complete batch, maximum requested 120s for Sync and 20s otherwise; blocking batches can exceed that bound and remain visible; 1000 batch execution floor; 10000 batch tail diagnostic only',
        storage_budget='All persistent cells use 4GiB actual owned logical/allocated bytes, 512MiB free reserve, 10ms controller checks and SIGUSR1 batch-boundary stop; no encoding-derived operation cap; controller CPU reported separately. Budget-stopped windows are not valid performance acceptance.',
        tail_policy='Below 10000 batches remains uncertain P99 coverage; never an added AB gate or exit2 condition',
        causal_policy='Paired parent comparisons are not main or original PR comparisons; no cross-runner absolute comparison, ratio multiplication, AA subtraction, retries or replacements',
        raw_retention='all attempts, failures, caps, histograms, ACK/reopen, process counters, original stderr and source identities',
        final_acceptance=False,available_comparison_surfaces=sorted({cell['surface'] for cell in cells}))
