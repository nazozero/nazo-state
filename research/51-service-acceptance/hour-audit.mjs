// Node.js 18+. Read archived receipts only; no network or measurement side effects.
import fs from "node:fs";
import path from "node:path";
import {fileURLToPath} from "node:url";
import {createHash} from "node:crypto";

const home=path.dirname(fileURLToPath(import.meta.url));
const root=process.argv[2]??path.join(home,"results","host-hour");
const output=process.argv[3];
const hashes={}, failures={};
const members={"admission":"hour-admission.jsonl","contract":"hour/contract.json","driver":"hour/driver.json",
               "summary":"hour/summary.json","samples":"hour/samples.jsonl"};
function input(name){
  const full=path.join(root,name);
  try{
    if(fs.statSync(full).size>4_000_000)throw Error("member exceeds the archive file-size bound");
    const bytes=fs.readFileSync(full);
    hashes[name]=createHash("sha256").update(bytes).digest("hex");
    return bytes.toString("utf8");
  }catch(e){failures[name]=e.message;return null;}
}
const payload={};
for(const [key,name] of Object.entries(members)){
  const s=input(name);
  if(s===null)continue;
  try{
    if(name.endsWith(".jsonl")){
      const rows=[];
      for(const [i,line] of s.split("\n").entries()){
        if(!line.trim())continue;
        try{rows.push(JSON.parse(line));}
        catch(e){failures[name+" line "+(i+1)]=e.message;}
      }
      payload[key]=rows;
    }else{payload[key]=JSON.parse(s);}
  }catch(e){failures[name]=e.message;}
}
let archived=null, manifestStatus=null;
if(fs.existsSync(path.join(root,"ARCHIVE-RECEIPT.json"))){
  try{
    archived=JSON.parse(input("ARCHIVE-RECEIPT.json"));
    manifestStatus=Object.fromEntries(Object.values(members).map(key=>[key,
      hashes[key]&&archived.files?.[key]?hashes[key]===archived.files[key]:null]));
  } catch(e){failures["ARCHIVE-RECEIPT.json"]=e.message;}
}
const audit=auditHour(payload);
audit.input={digests_sha256:hashes,read_or_parse_issues:failures,archived_digest_matches:manifestStatus,
             receipt_artifact_id:archived?.artifact??null,receipt_artifact_sha256:archived?.sha256??null,
             receipt_measurement_commit:archived?.measurement_commit??null,actions_run:archived?.run??null};
const bytes=JSON.stringify(audit)+"\n";
if(output)fs.writeFileSync(output,bytes,{flag:"wx"});else process.stdout.write(bytes);

function auditHour(receipt) {
  const c=receipt.contract??{}, d=receipt.driver??{}, u=receipt.summary??{}, samples=receipt.samples??[], trials=receipt.admission??[];
  const val=x=>Number.isFinite(x)?x:null;
  const first=(x,k)=>val(x?.[k]);
  const div=(x,y)=>val(x)!==null&&val(y)!==null&&y>0?x/y:null;
  const minus=(x,y)=>val(x)!==null&&val(y)!==null?x-y:null;
  const plus=a=>a.every(x=>val(x)!==null)?a.reduce((p,x)=>p+x,0):null;
  const round=(x,n=6)=>val(x)===null?null:+x.toFixed(n);
  const vals=a=>a.filter(x=>val(x)!==null);
  const median=a=>{const v=vals(a).sort((a,b)=>a-b);if(!v.length)return null; const i=v.length>>1;return v.length%2?v[i]:(v[i-1]+v[i])/2};
  const range=a=>{const v=vals(a);return {n:v.length,min:v.length?Math.min(...v):null,max:v.length?Math.max(...v):null}};
  const array=o=>o&&typeof o==="object"&&!Array.isArray(o)?o:{};
  const present=o=>o&&typeof o==="object"&&Object.keys(o).length>0;
  const bool=(req,fn)=>req?Boolean(fn()):null;
  const all=list=>list.includes(false)?false:list.includes(null)?null:list.every(Boolean);
  const snapshot=samples.filter(x=>x.processes), mins=snapshot.filter(x=>x.phase==="minute"), roles=["server","load","orchestrator"];
  const phase=name=>snapshot.find(s=>s.phase===name);
  const hz=val(c.clock_ticks_per_second), scheduled=c.seconds, offered=val(d.offered), completed=val(d.completed), cutoff=val(d.before_cutoff), rejected=val(d.dropped);
  const wall=div(val(d.wall_ns),1e9);
  const target=val(c.rate)!==null&&val(scheduled)!==null?c.rate*c.seconds:null;
  const delivery=bool([offered,completed,cutoff,rejected,target,wall,scheduled,d.errors,d.oracle_keys].every(x=>val(x)!==null),()=>
     scheduled===3600&&offered===target&&offered===completed&&rejected===0&&d.errors===0&&d.oracle_keys===8192&&cutoff>=.999*offered&&cutoff<=completed&&wall>=scheduled);
  const nsStages=["producer_lateness","user_fifo","encode","tcp_request_wall","due_to_reply"], hist={};
  for (const name of nsStages){const i=(d.ordered_stages??[]).indexOf(name),h=d.latency_ns?.[i]??{};
    hist[name]={n:val(h.count),p95_ns:val(h.p95),p99_ns:val(h.p99),p999_ns:val(h.p999)};
  }
  const counts=bool(present(d),()=>Object.values(hist).every(h=>h.n===completed&&h.p95_ns!==null&&h.p99_ns!==null&&
       (completed<100000||h.p999_ns!==null)));
  const warm=m=>m.minute>=10&&m.minute<=19, late=m=>m.minute>=50&&m.minute<=59;
  const processResource={};
  for (const role of roles){
    const pack=k=>{
      const all=mins.map(s=>first(s.processes?.[role],k));
      const get=(predicate)=>{const o=mins.filter(predicate); const v=o.map(s=>first(s.processes?.[role],k));
        return new Set(o.map(s=>s.minute)).size===10&&o.length===10&&vals(v).length===10?median(v):null};
      const a=get(warm),b=get(late);
      return {...range(all),warm_median:a,late_median:b,late_minus_warm:minus(b,a)};
    };
    const perRole=mins.map(s=>array(s.processes?.[role])), identities=[...new Set(perRole.filter(v=>v.pid!=null&&v.start_ticks!=null).map(v=>v.pid+"/"+v.start_ticks))];
    const mem=pack("pss_KiB"),budget=role==="server"?1024:role==="load"?8192:null;
    processResource[role]={rss_KiB:pack("rss_KiB"),pss_KiB:mem,identities,
      pss_growth_budget_KiB:budget!==null&&mem.warm_median!==null?Math.max(budget,.05*mem.warm_median):null,
      pss_growth_gate:bool(budget!==null&&mem.late_minus_warm!==null,()=>mem.late_minus_warm<=Math.max(budget,.05*mem.warm_median)),
      fd_count:range(perRole.map(p=>val(p.fd_count))),smaps_error_samples:perRole.filter(p=>p.smaps_error).length,
      io_error_samples:perRole.filter(p=>p.io_error).length};
  }
  const sockKeys=["rmem_alloc_B","rcvbuf_limit_B","wmem_alloc_B","sndbuf_limit_B","fwd_alloc_B","wmem_queued_B","optmem_B","backlog_B","drops"];
  const getRole=(s,r)=>array(s?.processes?.[r]);
  const scan=(p)=>{const errs=array(p.fd_scan_errors),n=val(p.tcp_fd_socket_count);const complete=p.sockmem_error==null&&p.state!=="Z"&&n!==null&&!Object.values(errs).some(x=>x>0)&&
    (n===0||sockKeys.every(k=>val(p.socket_components_sum?.[k])!==null));
    const useful=n!==null&&n>0&&present(p.socket_components_sum);return {n,complete,useful,errs}};
  const scomp=(p,k)=>{const a=scan(p);return a.useful?val(p.socket_components_sum?.[k]):a.complete&&a.n===0?0:null};
  const so={};
  for(const role of roles){
    const rs=mins.map(s=>getRole(s,role)), errors={};
    for(const p of rs){for(const [k,n] of Object.entries(array(p.fd_scan_errors)))errors[k]=(errors[k]??0)+n;
      if(p.sockmem_error)errors["sockmem_error: "+p.sockmem_error]=(errors["sockmem_error: "+p.sockmem_error]??0)+1;}
    so[role]={samples:rs.length,complete_scans:rs.filter(p=>scan(p).complete).length,
      partial_scans:rs.filter(p=>!scan(p).complete&&scan(p).useful).length,unobserved_scans:rs.filter(p=>!scan(p).complete&&!scan(p).useful).length,
      confirmed_tcp_socket_count:range(rs.map(p=>scan(p).n)),errors,
      observed_component_ranges:Object.fromEntries(sockKeys.map(k=>[k,range(rs.map(p=>scomp(p,k)))]))};
  }
  const queue=(s,k)=>present(s?.tcp_by_service_port)?(s.tcp_by_service_port[k]??0):null;
  const qfields=["server_tx_queue_B","server_rx_queue_B","client_tx_queue_B","client_rx_queue_B"];
  const matchLive=(s,side)=>{const need=side==="server"?["server"]:["load","orchestrator"], ps=need.map(r=>getRole(s,r));if(!present(s?.tcp_by_service_port)||!ps.every(p=>scan(p).complete))return null;
    const recorded=ps.reduce((n,p)=>n+scan(p).n,0),states=Object.entries(s.tcp_by_service_port).filter(([k])=>k.startsWith(side+"_state_")&&!k.endsWith("_06_count"));
    return recorded===states.reduce((n,[,v])=>n+v,0)};
  const endpoints={};
  for(const [side,rr] of [["server",["server"]],["client",["load","orchestrator"]]]){
    const coverage=mins.map(s=>matchLive(s,side));
    endpoints[side]={roles:rr,live_fd_vs_port_inventory_matches:coverage.filter(x=>x===true).length,
      mismatches:coverage.filter(x=>x===false).length,unobservable:coverage.filter(x=>x===null).length,
      complete_scan_component_ranges:Object.fromEntries(sockKeys.map(k=>[k,range(mins.map(s=>{const ps=rr.map(r=>getRole(s,r));return ps.every(p=>scan(p).complete)?plus(ps.map(p=>scomp(p,k))):null}))]))};
  }
  const perPhase={};
  for(const key of ["listener_baseline","idle_ready","load_drained_oracle_complete","after_close_1s","after_close_12s","after_close_65s"]){
    const s=phase(key);if(!s){perPhase[key]=null;continue}
    const byrole={};for(const r of roles){if(!s.processes[r])continue;const p=getRole(s,r),a=scan(p);
      byrole[r]={fd_count:val(p.fd_count),rss_KiB:val(p.rss_KiB),pss_KiB:val(p.pss_KiB),tcp_fd_socket_count:a.n,complete_socket_scan:a.complete,
                 scan_errors:a.errs,sockmem_error:p.sockmem_error??null,observed_socket_components:Object.fromEntries(sockKeys.map(k=>[k,scomp(p,k)]))};}
    perPhase[key]={time_from_listener_s:round(div(minus(s.mono_start_ns,phase("listener_baseline")?.mono_start_ns),1e9),3),roles:byrole,
      queues_B:Object.fromEntries(qfields.map(k=>[k,queue(s,k)])),states:Object.fromEntries(Object.entries(array(s.tcp_by_service_port)).filter(([k])=>k.includes("_state_")))};
  }
  const base=phase("listener_baseline"),post=phase("after_close_65s");
  const fd0=val(base?.processes?.server?.fd_count),fd1=val(post?.processes?.server?.fd_count);
  const recover=bool(fd0!==null&&fd1!==null&&present(post?.tcp_by_service_port),()=>fd0===fd1&&
    ["server_state_01_count","client_state_01_count",...qfields].every(k=>queue(post,k)===0));
  const ticks=x=>x&&val(x.utime_ticks)!==null&&val(x.stime_ticks)!==null?x.utime_ticks+x.stime_ticks:null;
  const phasesCPU={};
  for(const role of ["server","orchestrator"]){
    const start=getRole(phase("idle_ready"),role),end=getRole(phase("load_drained_oracle_complete"),role);
    phasesCPU[role]=start.pid!=null&&start.pid===end.pid&&start.start_ticks===end.start_ticks?round(div(minus(ticks(end),ticks(start)),hz)):null;
  }
  const t_srv=div(val(d.server_ticks),hz),t_load=div(val(d.client_cpu_ns),1e9),life=[val(u.service_lifecycle_cpu_s),val(u.load_process_lifecycle_cpu_s),val(u.orchestrator_lifecycle_cpu_s)];
  const use=(x)=>({seconds:round(x,6),us_per_completed:round(div(x===null?null:x*1e6,completed),6)});
  const mcount=mins.map(x=>x.minute),expected=Array.from({length:60},(_,i)=>i+1),missing=expected.filter(m=>!mcount.includes(m)),dup=[...new Set(mcount.filter((v,i)=>mcount.indexOf(v)!==i))];
  const sentCount=(pack)=>val(pack?.e2e_ns?.count)??0,partial=samples.filter(s=>s.phase==="sentinel_partial_window");
  const sentinelTotal=[...mins.map(s=>sentCount(s.sentinel)),...partial.map(s=>sentCount(s.values))].reduce((a,b)=>a+b,0);
  const errCount=samples.filter(s=>s.phase==="sentinel_error").length;
  const sentScores=val(u.sentinel_ok)!==null&&Array.isArray(u.sentinel_errors)&&val(u.sentinel_skipped)!==null;
  const sgate=bool(sentScores,()=>u.sentinel_ok===sentinelTotal&&u.sentinel_errors.length===errCount&&errCount===0&&u.sentinel_skipped===0);
  const admission=trials.map(r=>({rate:r.rate,rep:r.rep,offered:r.offered,dropped:r.dropped,completed:r.completed,
    before_cutoff:r.before_cutoff,cutoff_pct:round(100*r.before_cutoff/r.offered,5),pass:r.dropped===0&&r.before_cutoff>=.999*r.offered}));
  const chosen=[40000,20000,10000,5000].find(rate=>{const a=admission.filter(r=>r.rate===rate);return a.length===2&&a.every(r=>r.pass)&&new Set(a.map(r=>r.rep)).size===2})??null;
  const admissionOk=bool(chosen!==null&&val(c.rate)!==null,()=>chosen===c.rate&&
    JSON.stringify(admission.map(r=>[r.rate,r.rep]))===JSON.stringify([40000,20000,10000,5000].slice(0,[40000,20000,10000,5000].indexOf(chosen)+1).flatMap(r=>[[r,0],[r,1]])));
  const clear=all([delivery,recover,processResource.server.pss_growth_gate,processResource.load.pss_growth_gate,sgate]);
  const pRange=x=>Object.fromEntries(["generator_ns","tcp_ns","e2e_ns"].map(k=>[k,range(mins.map(s=>first(s.sentinel?.[k],x)))]));
  const sampledAt=mins.map(x=>x.mono_start_ns);
  const observedIntervals=sampledAt.slice(1).map((v,i)=>div(minus(v,sampledAt[i]),1e9));
  const minuteColumns=["minute","offset_since_idle_ready_s","server_rss_KiB","server_pss_KiB","load_rss_KiB","load_pss_KiB","orchestrator_rss_KiB","orchestrator_pss_KiB",...qfields,
      "server_observed_tcp_fds","load_observed_tcp_fds","orchestrator_observed_tcp_fds","sentinel_ok","sentinel_e2e_max_ns"];
  const minuteRows=mins.map(s=>[s.minute,round(div(minus(s.mono_start_ns,phase("idle_ready")?.mono_start_ns),1e9),3),...roles.flatMap(r=>["rss_KiB","pss_KiB"].map(k=>first(s.processes?.[r],k))),
      ...qfields.map(k=>queue(s,k)),...roles.map(r=>first(s.processes?.[r],"tcp_fd_socket_count")),sentCount(s.sentinel),first(s.sentinel?.e2e_ns,"max_ns")]);
  return {schema:"u51-hour-audit/v1",contract_identity:{source:c.source??null,candidate_sha256:c.candidate_sha256??null,load_sha256:c.load_sha256??null,runner_sha256:c.runner_sha256??null,observer_sha256:c.observation_sha256??null,
      hz,rate:val(c.rate),active:val(c.active_load),idle:val(c.idle_extra),dedicated_observer:c.observer_has_dedicated_cpu??null},
    admission:{rows:admission,highest_passing_rate:chosen,summary_selected_rate:val(u.selected_rate),agrees_with_contract_and_attempt_order:admissionOk},
    delivery:{scheduled_s:val(scheduled),drain_inclusive_wall_s:wall,extension_beyond_cutoff_s:minus(wall,scheduled),expected_offers:target,offered,accepted:minus(offered,rejected),completed,locally_rejected:rejected,
      offer_conservation:bool([completed,rejected,offered].every(x=>x!==null),()=>completed+rejected===offered),before_cutoff:cutoff,after_cutoff_completed:minus(completed,cutoff),
      cutoff_pct_of_offered:round(div(cutoff===null?null:cutoff*100,offered),8),drained_ops_per_s:round(div(completed,wall),4),errors:val(d.errors),oracle_keys:val(d.oracle_keys)},
    stages_global_completed_only:hist,counts_match:counts,latency_note:"Driver quantiles are whole-run HDR summaries. They cannot be reconstructed from minute samples or decomposed by subtracting percentiles.",
    cpu:{measurement:{server:use(t_srv),load_including_producer:use(t_load),server_plus_load:use(plus([t_srv,t_load])),exact_orchestrator:null,server_cores:round(div(t_srv,wall))},
       lifecycle:{server:use(life[0]),load:use(life[1]),orchestrator_including_observation:use(life[2]),all_three:use(plus(life))},
       idle_ready_to_post_oracle_proc_cpu_s:phasesCPU,
       note:"Lifecycle CPU contains setup, validation and post-close observation and is per-process from the runner receipt. Proc-tick deltas bracket the full driver, not its exact offered window. Observer CPU is within orchestrator CPU; independent kernel softirq/host CPU is unassigned."},
    topology_checks:{minute_labels:mcount.length,missing_1_to_60:missing,duplicates:dup,extra:mcount.filter(m=>!expected.includes(m)),
      labels_1_to_60_seen_once:missing.length===0&&!dup.length,expected_labels_in_first_60_in_order:JSON.stringify(mcount.slice(0,60))===JSON.stringify(expected),actual_spacing_s:range(observedIntervals),measurement_role_identities_stable:roles.every(r=>processResource[r].identities.length===1),
      time_note:"Minute labels start at driver launch, including preload and oracle. They are sparse process/sentinel samples, not 60 separate main-workload histograms."},
    memory_by_role:processResource,
    tcp:{by_endpoint_payload_ranges_B:Object.fromEntries(qfields.map(k=>[k,range(mins.map(s=>queue(s,k)))])),SO_MEMINFO_by_role:so,SO_MEMINFO_by_endpoint:endpoints,
      coverage_note:"Server and client are separate endpoints. Client component sums only use samples with both load and orchestrator scans complete. Process-level observed values may be partial. Limits, wmem_queued, other allocations, and TCP payload queues overlap and are never added. Snapshots are instantaneous; orphan/TIME_WAIT sockets cannot be charged to live process SO_MEMINFO."},
    phases:perPhase,minutes:{columns:minuteColumns,rows:minuteRows},
    sentinel:{sample_count_summed:sentinelTotal,summary_ok:val(u.sentinel_ok),event_errors:errCount,summary_errors:Array.isArray(u.sentinel_errors)?u.sentinel_errors.length:null,
      skipped:val(u.sentinel_skipped),minute_ok_count:range(mins.map(s=>sentCount(s.sentinel))),partial_window_count:partial.map(s=>sentCount(s.values)),
      minute_median_ranges_ns:pRange("median_ns"),minute_max_ranges_ns:pRange("max_ns"),note:"Sparse 1 Hz independent PING. No main-load percentiles or deadline counts can be inferred from its samples."},
    gates:{delivery_recomputed:delivery,delivery_reported:u.delivery_gate??null,fd_queue_recovery_recomputed:recover,fd_queue_recovery_reported:u.fd_queue_recovery_gate??null,
      server_pss_recomputed:processResource.server.pss_growth_gate,load_pss_recomputed:processResource.load.pss_growth_gate,sentinel_recomputed:sgate,
      runner_gates_combined:clear,raw_main_counts_and_minute_sids_complete:all([counts,missing.length===0&&dup.length===0,admissionOk]),
      note:"Null means unavailable. A failed or partial run is retained. No numerical latency SLA, long-term growth guarantee, whole-VM memory cap or dataset limit is implied."}};
}
