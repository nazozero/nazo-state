"""Recompute the frozen #138 acceptance from the eleven original, unmodified Actions ZIPs."""
from array import array
from collections import defaultdict
import csv
import hashlib
import io
import json
import lzma
from pathlib import Path
import re
import statistics
import struct
import sys
import zipfile

FINAL = "b8c1a6ee4ffde7a4759fd5a151e344e34ee3af74"
BASE = "73510f489343fdeea676553da01ef499e09e3566"
ROOT = Path(sys.argv[1])
def med(v): return round(statistics.median(v), 6)
def bounds(rows, key):
    a = [int(r[key]) for r in rows]
    return dict(first=a[0], median=med(a), last=a[-1], minimum=min(a), maximum=max(a))
def nearest(a, n):
    return a[(len(a)*n+999)//1000-1]
def rows(z,k):
    return list(csv.DictReader(io.StringIO(z.read(k).decode())))
def js(z,k):
    return json.loads(z.read(k))
def lines(z,k):
    return [json.loads(r) for r in z.read(k).splitlines() if r.strip()]
def same(a,b): return abs(float(a)-float(b)) < 1e-4
def grouped(rows, keys):
    d=defaultdict(list)
    for r in rows: d[tuple(r[k] for k in keys)].append(r)
    return d
def map_metrics(group, fields):
    return {k:med([float(r[f]) for r in group]) for k,f in fields.items()}
def pair_report(group, arm_key, a, b, fields):
    x={int(v["round"]):v for v in group if v[arm_key]==a}
    y={int(v["round"]):v for v in group if v[arm_key]==b}
    assert x and x.keys()==y.keys()
    return {m:{"B_over_A":med([float(y[i][v])/float(x[i][v]) for i in x]),"B_higher":sum(float(y[i][v])>float(x[i][v]) for i in x),"rounds":len(x)} for m,v in fields.items() if all(float(x[i][v])>0 for i in x)}
def tcp_soak(z,kind):
    s=js(z,kind+".json"); data=rows(z,kind+".csv")
    assert [int(d["epoch"]) for d in data]==list(range(s["epochs"]))
    assert all(int(d["pid"])==s["process"] for d in data)
    assert s["mode"]==kind and sum(int(d["commands"]) for d in data)==s["data_commands"]
    assert abs(float(data[-1]["elapsed_s"])-s["seconds"])<=1e-6 and s["seconds"]>=1800
    assert s["natural_expiry_verified"]==s["epochs"]-1 and s["final_reopen"]==(kind!="memory")
    assert all(float(a["elapsed_s"])<float(b["elapsed_s"]) for a,b in zip(data,data[1:]))
    return {"seconds":s["seconds"],"epochs":len(data),"checked_data_commands":s["data_commands"],"natural_expiry_checks":s["natural_expiry_verified"],"SIGKILL_reopens":int(s["final_reopen"]),"keys_checked_on_durable_reopen":1024 if s["final_reopen"] else 0,"final_live_keys":int(data[-1]["live_keys"]),"server_elf":s["server_sha256"],"resources":{k:bounds(data,k) for k in ("pss_kib","rss_high_kib","fds","threads","directory_bytes")}}
def embedded_soak(z):
    a=rows(z,"samples.csv"); first,last=a[0],a[-1]
    assert first["event"]=="start" and last["event"]=="verified"
    counts="checked_ops reads updates takes refills barriers checkpoints reopens full_checks ttl_written ttl_expired_checked take_hits refills_after_take cycled_keys".split()
    for k in counts+["elapsed_s","consumer_thread_cpu_ns"]:
        vs=[float(r[k]) for r in a]
        assert vs==sorted(vs),k
    assert all(sum(int(r[k]) for k in ("reads","updates","takes","refills"))==int(r["checked_ops"]) for r in a)
    assert float(last["elapsed_s"])>=1800 and int(last["reopens"])>=6 and last["ttl_written"]==last["ttl_expired_checked"]
    verdict=z.read("deadline.txt").decode().strip()
    return {"seconds":float(last["elapsed_s"]),"counts":{k:int(last[k]) for k in counts},"resource_samples_without_setup":len(a)-1,"resources":{k:bounds(a[1:],k) for k in ("threads","fd_including_proc_dir","pss_kib","rss_kib","hwm_kib","wal_bytes")},"deadline_reopen":verdict}
def hot(z):
    a=rows(z,"rounds.csv"); cross=rows(z,"cross-kill.csv")
    assert len(a)==24 and all(int(r["ack"])==1024 and r["reopen_verified"]=="True" for r in a)
    for r in a:
        r["qps"]=int(r["ack"])*1e9/int(r["wall_ns"])
        r["cpu_us_op"]=int(r["worker_cpu_ns"])/1000/int(r["ack"])
    cols={"qps":"qps","p99_ns":"p99_ns","p999_ns":"p999_ns","worker_cpu_us_op":"cpu_us_op","pss_kib":"pss_kib"}
    output=[]
    for (p,),gr in grouped(a,["pattern"]).items():
        for (arm,),g in grouped(gr,["arm"]).items():
            assert len(g)==6 and len({r["round"] for r in g})==6
            output.append(dict(pattern=p,arm=arm,**map_metrics(g,cols)))
        output.append(dict(pattern=p,paired=pair_report(gr,"arm","base","candidate",cols)))
    assert len(cross)==4 and len({(v["writer"],v["reader"],v["pattern"]) for v in cross})==4
    assert all(int(v["exit_after_SIGKILL"])==-9 and int(v["reopened_exact_value_bytes"])==16384 and int(v["ack"])==1024 for v in cross)
    return {"normal_windows":len(a),"normal_ACK":sum(int(v["ack"]) for v in a),"normal_reopens":len(a),"SIGKILL_cross_reopens":len(cross),"cross_ACK":sum(int(v["ack"]) for v in cross),"cross_rows":cross,"metrics":output}
def embedded(z):
    a=lines(z,"windows.jsonl");i=js(z,"identities.json")
    assert i["baseline"][0]==BASE and i["candidate"][0]==FINAL
    assert i["executable_A"]!=i["executable_B"]
    assert all(r["ops"]>0 and r["rows"]==r["verified_rows"] and ((r["reopen_ms"] is not None)==(r["mode"]!="memory")) for r in a)
    groups=grouped(a,["mode","work","bytes","callers"])
    out=[]
    for k,g in sorted(groups.items()):
        arms={}; col={v:v for v in ("qps","cpu_ns_op","p99_us","p999_us","pss_kib")}
        for (arm,),v in grouped(g,["arm"]).items():
            assert len(v)==4 and len({r["round"] for r in v})==4
            arms[arm]=map_metrics(v,col)
        assert set(arms)=={"A","B","K"}
        pair=pair_report(g,"arm","A","B",col)
        out.append(dict(case=list(k),arms=arms,paired=pair,peer_qps_lower=arms["B"]["qps"]<arms["K"]["qps"],peer_p99_higher=arms["B"]["p99_us"]>arms["K"]["p99_us"],baseline_qps_lower=pair["qps"]["B_over_A"]<1,baseline_p99_higher=pair["p99_us"]["B_over_A"]>1))
    return dict(case_order=["mode","work","bytes","callers"],arms={"A":"baseline","B":"candidate","K":"Kevy"},windows=len(a),ops=sum(r["ops"] for r in a),reopens_by_arm={k:sum(r["reopen_ms"] is not None for r in a if r["arm"]==k) for k in ("A","B","K")},cases=out)
def peers(z):
    a=lines(z,"raw.jsonl");i=js(z,"identity.json")
    assert i["engines"]["candidate"]["commit"]==FINAL
    assert all(r["validated"] and r["ops"]>0 for r in a)
    out=[]
    for (profile,),g in grouped(a,["profile"]).items():
        arms={}
        for (arm,),rs in grouped(g,["arm"]).items():
            assert len(rs)==3
            for r in rs:
                r["qps"]=1e9*r["ops"]/r["ns"];r["p99_us"]=r["batch_p99_ns"]/1000
                r["p999_us"]=r["batch_p999_ns"]/1000;r["cpu_ns_op"]=1e9*r["processes_cpu_ticks"]/r["ticks_per_s"]/r["ops"]
                r["pss_kib"]=r["after_kib"]["Pss"]
                assert r["source_commit"]==i["engines"][arm]["commit"] and r["elf_sha256"]==i["engines"][arm]["elf_sha256"]
            arms[arm]=map_metrics(rs,{v:v for v in ("qps","p99_us","p999_us","cpu_ns_op","pss_kib")})
        reported={r["arm"]:r for r in js(z,"summary.json") if r["profile"]==profile}
        assert all(same(v["qps"],reported[k]["throughput_median"]) and same(v["p99_us"],reported[k]["p99_batch_us_median"]) for k,v in arms.items())
        external=[k for k in arms if k not in ("baseline","candidate")]
        top=max(external,key=lambda k:arms[k]["qps"]);tail=min(external,key=lambda k:arms[k]["p99_us"])
        out.append(dict(profile=profile,arms=arms,fastest_external=top,lowest_p99_external=tail,candidate_qps_vs_fastest=med([arms["candidate"]["qps"]/arms[top]["qps"]]),candidate_p99_vs_lowest=med([arms["candidate"]["p99_us"]/arms[tail]["p99_us"]])))
    return dict(windows=len(a),ops=sum(r["ops"] for r in a),omitted=i.get("omitted",{}),profiles=out)
def sync_peers(z):
    a=rows(z,"results.csv")
    assert len(a)==36 and len({(r["round"],r["width"],r["engine"]) for r in a})==36
    assert all(int(r["set_acks"])==1536 and int(r["keys_verified_after_sigkill"])==128 for r in a)
    return dict(windows=len(a),SIGKILL_reopens=len(a),ACK=sum(int(r["set_acks"]) for r in a),keys_verified=sum(int(r["keys_verified_after_sigkill"]) for r in a),results=[dict(width=w,arm=arm,**map_metrics(g,{"qps":"commands_per_second","p99_us":"p99_us","server_cpu_us":"server_cpu_us","pss_kib":"pss_kib"})) for (w,arm),g in grouped(a,["width","engine"]).items()])
def interop(z):
    a=js(z,"interop.json")["windows"]
    assert len(a)==16 and len({(v["format"],v["mode"],v["server"],v["checkpoint"]) for v in a})==16 and all(v["incr_acks"]==2048 and v["last_ack"]==12046 for v in a)
    return dict(SIGKILL_reopens=len(a),ACK=sum(v["incr_acks"] for v in a),keys=["counter","invalid","max"],modes=sorted({v["mode"] for v in a}),formats=sorted({v["format"] for v in a}),servers=sorted({v["server"] for v in a}),post_checkpoint_DECR_verified=8)
def writer(z):
    a=rows(z,"summary.csv")
    assert all(int(r["pairs"])==8 and 0<=int(r["candidate_writer_overlaps"])<=8 and 0<=int(r["base_writer_overlaps"])<=8 for r in a)
    return {"summary":a}
def arrival(z):
    meta=js(z,"identity.json"); records=lines(z,"windows.jsonl"); ar=("A","AA","B")
    assert z.read("B.commit").decode().strip()==FINAL and z.read("A.commit").decode().strip()==BASE
    hashes=meta["server"]; assert hashes["A"]==hashes["AA"] and hashes["A"]!=hashes["B"]
    cols=("schedule_to_start","start_to_last_byte","schedule_to_last_byte")
    pools={a:{m:array("Q") for m in cols} for a in ar}; per_window={}; worst={}; speed=defaultdict(list)
    cs=meta["connections"]; per=meta["per_connection"]; rate=meta["offered_rate"]; count=cs*per
    indices={r["trace"]:r for r in rows(z,"lossless/index.csv")}; assert len(records)==len(indices)==18
    assert len({tuple(r["order"]) for r in records})==6 and len({(r["round"],r["arm"]) for r in records})==18
    for rec in records:
        arm,rnd,name=rec["arm"],rec["round"],rec["trace"]; i=indices[name]; w={"<u4":4,"<u8":8}[i["dtype"]]
        assert int(i["samples"])==count==rec["ops"] and rec["validated"]
        block=lzma.decompress(z.read("lossless/"+name+".xz")); assert len(block)==4*w*count
        columns=[]
        for field in range(4):
            joined=bytearray(w*count)
            for by in range(w):
                offset=(field*w+by)*count
                joined[by::w]=block[offset:offset+count]
            values=array("I" if w==4 else "Q");values.frombytes(joined);assert values.itemsize==w
            if sys.byteorder!="little": values.byteswap()
            columns.append(values)
        raw=bytearray(count*32); guard=[-1]*cs; local={k:[] for k in cols}
        for ix,(lag,write,transfer,validation) in enumerate(zip(*columns)):
            lane,j=divmod(ix,per);slot=j*cs+lane;due=slot*10**9//rate
            start=due+lag;sent=start+write;received=sent+transfer;checked=received+validation
            assert guard[lane]<=start;guard[lane]=checked
            struct.pack_into("<QQQQ",raw,ix*32,start,sent,received,checked)
            for k,v in zip(cols,(lag,write+transfer,lag+write+transfer)):
                local[k].append(v); prior=worst.get((arm,k))
                if prior is None or v>prior["metric_ns"]:
                    worst[arm,k]=dict(round=rnd,slot=slot,metric_ns=v,due_ns=due,start_ns=start,sent_ns=sent,received_ns=received,checked_ns=checked)
        assert hashlib.sha256(raw).hexdigest()==i["sha256"]==rec["trace_sha256"]
        done=rec["counters"]["DONE"]["server"]; ready=rec["counters"]["READY"]["server"]
        cpu_us=1e6*sum(done[k]-ready[k] for k in ("utime","stime"))/rec["ticks_per_s"]/count
        speed[arm].append((count*1e9/max(guard),cpu_us))
        for m,values in local.items():
            pools[arm][m].extend(values); values.sort()
            per_window[arm,rnd,m]=[nearest(values,n)/1000 for n in (990,999)]
    pooled_ref={(r["arm"],r["metric"]):r for r in rows(z,"pooled.csv")}
    paired_ref={(r["metric"],r["quantile"]):r for r in rows(z,"paired.csv")}
    abs_values={}; paired=[]
    for a in ar:
        abs_values[a]={}
        for k in cols:
            v=sorted(pools[a][k]);ref=pooled_ref[a,k]
            s={"count":len(v),"p99_us":nearest(v,990)/1000,"p999_us":nearest(v,999)/1000,"max_us":max(v)/1000}
            assert all(same(x,ref[n]) for n,x in s.items()),(a,k,s,ref)
            s["worst_request"]=worst[a,k];abs_values[a][k]=s
    for k in cols:
        for j,q in enumerate(("p99_us","p999_us")):
            row=dict(metric=k,quantile=q)
            for a,b in (("A","AA"),("A","B"),("AA","B")):
                vs=[per_window[b,r,k][j]/per_window[a,r,k][j] for r in range(1,7)]
                ref=paired_ref[k,q];name=b+"/"+a
                assert abs(med(vs)-float(ref[name+"_median"]))<=0.000051 and sum(x>1 for x in vs)==int(ref[name+"_gt1"])
                row[name]=dict(median=med(vs),greater_than_one=sum(x>1 for x in vs))
            paired.append(row)
    return dict(host=meta["hostname"],windows=18,per_window=count,validated_ops=count*18,arrival_rate=rate,server_elf=hashes,performance={a:{"completion_qps":med([v[0] for v in g]),"server_cpu_us_op":med([v[1] for v in g])} for a,g in speed.items()},from_raw=abs_values,paired=paired)
def lane(names):
    for k in ("memory","write","sync"):
        if k+".json" in names and k+".csv" in names:return k
    for k,marker in [("embedded-soak","samples.csv"),("arrival","lossless/index.csv"),("hot-sync","cross-kill.csv"),("sync-peers","results.csv"),("peers","raw.jsonl"),("embedded","identities.json"),("interop","interop.json"),("writer","processes.csv")]:
        if marker in names:return k
    return None
class Members:
    def __init__(self,z,root):
        self.z=z; self.root=root
    def read(self,k):return self.z.read(self.root+k)
processors={"embedded-soak":embedded_soak,"arrival":arrival,"hot-sync":hot,"sync-peers":sync_peers,"peers":peers,"embedded":embedded,"interop":interop,"writer":writer}
out={"candidate":FINAL,"baseline":BASE,"panels":{}}
required=set(processors)|{"memory","write","sync"}
for path in sorted(ROOT.rglob("*.zip")):
    with zipfile.ZipFile(path) as z:
        names=z.namelist()
        prefixes=[""]+[v[:-len("revision.txt")] for v in names if v.endswith("/revision.txt")]
        for prefix in dict.fromkeys(prefixes):
            keys={n[len(prefix):] for n in names if n.startswith(prefix)}
            k=lane(keys)
            if k is None:continue
            u=Members(z,prefix)
            source=u.read("soak-source.txt" if k=="embedded-soak" else "revision.txt").decode().splitlines()
            if not source or source[0]!=FINAL:continue
            assert k not in out["panels"],("duplicate final ZIP",k,path)
            data=processors[k](u) if k in processors else tcp_soak(u,k)
            out["panels"][k]={"zip":path.name,"sha256":hashlib.sha256(path.read_bytes()).hexdigest(),"source":source[:3],"result":data}
            break
missing=sorted(required-out["panels"].keys())
if missing:
    raise SystemExit("Missing final candidate panels: "+", ".join(missing))
assert len({tuple(p["source"][:3]) for p in out["panels"].values()})==1
print(json.dumps(out,ensure_ascii=False,indent=1,allow_nan=False))
