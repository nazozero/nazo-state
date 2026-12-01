// Recompute the U short-window tables with Node.js 18+.
import { readFileSync } from "node:fs";
const root = new URL("./", import.meta.url);
const data = {};
for (const name of ["scale","saturation","sync","tail","valkey"]) {
  const sub = name === "valkey" ? "host-valkey" : "host-directed";
  const base = "results/" + sub + "/" + name;
  const manifest = JSON.parse(readFileSync(new URL(base + ".manifest.json", root), "utf8"));
  if (data.hz && data.hz !== manifest.clock_hz) throw Error("mixed clock tick frequencies");
  data.hz = manifest.clock_hz;
  data[name] = readFileSync(new URL(base + ".jsonl", root), "utf8").trim().split("\n").map(s => JSON.parse(s));
  if (data[name].length !== manifest.runs.length) throw Error("incomplete panel " + name);
}
function renderTables(data) {
 const med=v=>{const a=[...v].sort((x,y)=>x-y),i=a.length>>1;return a.length%2?a[i]:(a[i-1]+a[i])/2};
 const f=(v,p=3)=>v===null||v===undefined?"—":v.toFixed(p);
 const mm=(rr,fn,p=3)=>f(med(rr.map(fn)),p);
 const range=(rr,fn,p=3)=>{const a=rr.map(fn);return f(Math.min(...a),p)+"–"+f(Math.max(...a),p)};
 const cq=r=>[r.completed*1e9/r.wall_ns/1000,100*r.before_cutoff/r.offered,r.server_ticks*1e6/data.hz/r.completed,r.client_cpu_ns/1e3/r.completed];
 const cpu=r=>{const q=cq(r);return q[2]+q[3]};
 const pct=(r,i,q)=>r.latency_ns[i][q]/1e6, serverps=(r,part,k)=>r.peak_kib[part][k]/1024;
 const mem=[...data.scale,...data.saturation,...data.valkey];
 for(const r of mem){if(r.errors || r.completed+r.dropped!==r.offered || r.oracle_keys!==8192 || r.latency_ns.some(h=>h.count!==r.completed))throw Error("memory accounting");}
 for(const r of [...data.sync,...data.tail])if(r.errors||r.completed+r.dropped!==r.offered||r.tcp_ns.count!==r.completed||r.e2e_ns.count!==r.completed)throw Error("probe accounting");
 const md=[],write=s=>md.push(s),group=(ar,fn)=>{let groups=new Map();for(const r of ar){const key=fn(r);if(!groups.has(key))groups.set(key,[]);groups.get(key).push(r)}return [...groups].map(([k,v])=>[k,v.sort((a,b)=>a.rep-b.rep)])};
 const tab=(cols,rr)=>{write("| "+cols.join(" | ")+" |");write("|"+cols.map(()=>"---").join("|")+"|");for(const row of rr)write("| "+row.join(" | ")+" |");write("")};
 write("# U 独立短窗验收");
 write("");write("固定服务候选 `49d1cd59afd024985e770cdaa101c49a762d3615`，使用 Rust 1.100.0。44 个定向进程位于 AMD EPYC 7763 的四 vCPU Azure guest；8 个 Valkey 对照进程另在 EPYC 9V45 四 vCPU guest 内配对。两组开放负载面板各分配 1 个服务 vCPU、1 个生产者 vCPU 和 2 个负载工作 vCPU。Sync 面板的独立 GET 探针与写入端各占 1 个 vCPU。本文的轮号在各自面板内有效。 [定向环境](results/host-directed/environment.txt) · [Valkey 环境](results/host-valkey/environment.txt)");
 write("");write("## 开放负载与资源");write("");
 write("同一负载器发出 80/20 GET/SET，8,192 键、64 B 值。吞吐用完成数除以含排空的墙钟。截止率以全部计划请求为分母，分位数以成功受理并完成的请求为总体。CPU 按完成请求分摊，分开给出服务进程与 Rust 负载进程，后者含生成器。两者之和不含 Python 空闲连接控制进程及未记入两 PID 的内核工作。RSS/PSS 是各自进程 0.5 秒抽样峰值；两峰不保证同一时刻。下表用各轮中位数，方括号为轮间范围。");write("");
 const g=[...group(data.scale,r=>`同 ELF · ${r.active}/${r.idle} · ${r.arm==="poller"?"poll":"epoll"}`),...group(data.saturation,r=>`正式 · ${r.rate/1000}k/s`),...group(data.valkey,r=>`对照 · ${r.arm==="candidate"?"Nazo":"Valkey"}`)];
 
 tab(["工况","轮数","排空 k/s","服务核","截止 %","客户端未受理数/轮","CPU µs/op 服务 / 负载 / 合计","峰值 RSS/PSS MiB 服务；负载","端到端 P95 / P99 / P99.9 ms","端到端 P99.9 范围 ms"],g.map(([k,ds])=>[k,ds.length,mm(ds,r=>cq(r)[0],2),mm(ds,r=>r.server_ticks/data.hz*1e9/r.wall_ns),mm(ds,r=>cq(r)[1],3),range(ds,r=>r.dropped,0),[r=>cq(r)[2],r=>cq(r)[3],cpu].map(fn=>mm(ds,fn,2)).join(" / "),["server","client"].map(part=>["Rss","Pss"].map(m=>mm(ds,r=>serverps(r,part,m),2)).join("/")).join("；"),["p95","p99","p999"].map(q=>mm(ds,r=>pct(r,4,q))).join(" / "),range(ds,r=>pct(r,4,"p999"))]));
 write("4/500 的服务 CPU/op 有明显下降，服务占核仅从约 0.998 下降到 0.914；两臂实际完成量不同。4/0 的合计 CPU/op 各有两轮占优。独立 Valkey 配对中 Nazo 服务 CPU/op 四轮均较低，但端到端 P99.9 三轮较高、一轮较低。\n\n同 ELF 档位和 Valkey 对照均以 60k/s 到达 4 秒。正式饱和度面板为 4 活跃、0 附加空闲，各点 6 秒，仅两轮。120k/s 与 240k/s 均已大量未受理，完成者的尾延迟不能代表所有到达。所有开放进程的已受理请求均排空，8,192 个键的终态均通过。 [原始调度数据](results/host-directed/scale.jsonl) · [负载曲线](results/host-directed/saturation.jsonl) · [Valkey 配对](results/host-valkey/valkey.jsonl)");write("");
 const paired=(aa,bb,f)=>aa.map(a=>{const b=bb.find(x=>x.rep===a.rep);return f(a)/f(b)});
 const wrap=(v)=>`${f(med(v))} [${f(Math.min(...v))}–${f(Math.max(...v))}]，${v.filter(n=>n<1).length}/${v.length}`;
 write("### 逐轮配对及分段反例");write("");write("每一比值先按相同轮号用左臂除以右臂，再取中位与范围；计数为左臂严格较低的轮数。过载时的 CPU/op 包含本轮未受理工作产生的进程成本。");write("");
 const pairedSpecs=[...([0,500].map(i=>[ `4/${i} epoll/poll`,data.scale.filter(r=>r.idle===i&&r.arm==="epoller"),data.scale.filter(r=>r.idle===i&&r.arm==="poller")])),["4/0 Nazo/Valkey",data.valkey.filter(r=>r.arm==="candidate"),data.valkey.filter(r=>r.arm==="valkey")]];
 tab(["配对","服务 CPU/op","合计 CPU/op","计划→回复 P99.9","FIFO P99.9","TCP 段 P99.9"],pairedSpecs.map(([k,a,b])=>[k,...[r=>cq(r)[2],cpu,r=>pct(r,4,"p999"),r=>pct(r,1,"p999"),r=>pct(r,3,"p999")].map(fn=>wrap(paired(a,b,fn)))]));
 write("同请求的源时间戳才能定位首次新增等待；各段分位不能相加或相减归因。TCP 段包含发送、服务端调度与执行、回程及客户端校验。");write("");
 write("## Sync 连接轮转");write("");
 const groups=group(data.sync,r=>`${r.delay_us?"+5 ms":"真实同步"} · ${r.arm==="sliced"?"250 µs":"无时限"}`);
 const bc=r=>(r.aggressor?.commands??0)+r.completed;
 const mixcpu=r=>[(r.server_ticks/data.hz)*1e6/bc(r),(r.probe_cpu_ns+(r.aggressor?.cpu_ns??0))/1e3/bc(r)];
 tab(["工况","轮数","逐轮本地未受理 / 逐轮按时完成","写者 k/s","GET TCP P95 / P99 ms","TCP P99 范围 ms","计划→回复 P95 / P99 ms","真实 fdatasync P50 ms","TCP 区间与同步跨度重合 %"],groups.map(([k,ds])=>[k,ds.length,ds.map(r=>r.dropped).join(",")+" / "+ds.map(r=>r.before_cutoff).join(","),mm(ds,r=>r.aggressor.commands*1e6/r.aggressor.wall_ns,2),["p95","p99"].map(q=>mm(ds,r=>r.tcp_ns[q]/1e6)).join(" / "),range(ds,r=>r.tcp_ns.p99/1e6),["p95","p99"].map(q=>mm(ds,r=>r.e2e_ns[q]/1e6)).join(" / "),mm(ds,r=>r.sync.real_ns.p50/1e6),mm(ds,r=>100*r.sync_overlap_tcp_ns.count/r.completed,2)]));
 for(const d of [0,5000]){const a=data.sync.filter(r=>r.arm==="sliced"&&r.delay_us===d),b=data.sync.filter(r=>r.arm==="uncapped"&&r.delay_us===d);write(`${d?"+5 ms":"真实同步"}轮转/无时限的受理 GET TCP P99 配对比 ${wrap(paired(a,b,r=>r.tcp_ns.p99))}。`)}write("");
 write("真实同步下，轮转写者吞吐四轮均较低，配对比 0.914–0.946；探针获益伴随可测写端成本。每轮计划 10,000 个 GET；未受理可能来自探针 128 个待回复上限或非阻塞发送 would-block。TCP 从成功发送后到客户端 recv 返回。附加 5 ms 位于实际 fdatasync 之前；表中重合匹配仪器的**完整跨度**，含追加等待，真实同步 P50 单列。在该跨度内重合的请求比例不等于耗时占比。250 µs 只在命令间检查。每轮有效 GET 不足 100,000，不报告 P99.9。 [逐轮 Sync 数据](results/host-directed/sync.jsonl)");write("");
 write("## 独立 GET 与集中到期、大对象");write("");
 const tail=group(data.tail,r=>r.case);
 tab(["工况","轮数","GET TCP P95 / P99 ms","逐轮 TCP 最大 ms","计划→回复 P95 / P99 ms","逐轮 sweep ≥200 µs / 重合请求","逐轮命令 ≥200 µs / 重合请求"],tail.map(([k,ds])=>[k,ds.length,["p95","p99"].map(q=>mm(ds,r=>r.tcp_ns[q]/1e6)).join(" / "),ds.map(r=>f(r.tcp_ns.max/1e6)).join(", "),["p95","p99"].map(q=>mm(ds,r=>r.e2e_ns[q]/1e6)).join(" / "),...["sweep","command"].map(t=>ds.map(r=>r.trace[t].durations_ns.count+"/"+r.trace[t].overlap_tcp_ns.count).join(", "))]));
 write("每轮计划 8,000 个 GET。idle 为同探针单独运行；large 为独立 512 KiB GET 压力；expiry 为 65,536 个 256 B 值同期限，expiry_none 大小相同且无期限。仅记录 ≥200 µs 的服务端跨度，每格两轮。集中到期的最长 sweep 分别为 2.473/2.612 ms，与 sweep 重合的最慢 GET 为 2.083/2.202 ms。大对象两轮中达到阈值的命令各与一条 GET 重合，重合 GET 的 TCP 最大仅为 0.097/0.591 ms，不能完整解释该工况 3.286/4.345 ms 的最大值。重合给出时间顺序线索，全部短命令及 scheduler off-CPU 状态仍欠缺。 [逐轮资源与跨度](results/host-directed/tail.jsonl)");write("");
 write("### 同步与干扰面板的资源口径");write("");
 tab(["工况","服务 / 客户端 / 合计 CPU µs/已完成操作","服务初始 RSS/PSS → 收尾 RSS/PSS MiB"],[...groups,...tail].map(([k,ds])=>[k,[r=>mixcpu(r)[0],r=>mixcpu(r)[1],r=>mixcpu(r)[0]+mixcpu(r)[1]].map(fn=>mm(ds,fn,2)).join(" / "),["base_kib","final_kib"].map(part=>["Rss","Pss"].map(x=>mm(ds,r=>r[part][x]/1024,2)).join("/")).join(" → ")]));
 write("分母为已完成 GET 与独立干扰命令之和，含各自排空；CPU 来自服务 utime+stime 与探针/写者 CPU，三者的起止边界略有差异。初始、收尾采样均来自服务。原始短探针未采客户端 RSS/PSS、双方 TCP 实际分配或完整清理 CPU，不能借用其他面板填补。Sync 消融两臂带相同同步钩子；到期/大对象实验启用耗时跨度跟踪。这里没有同工作量的插桩开关配对，无法量化观察者净开销。");write("");
 write("<details><summary>开放负载逐轮明细</summary>");write("");
 tab(["工况/轮号","排空 k/s","截止/计划","服务/负载 CPU µs/op","E2E P95/P99/P99.9 ms","FIFO/TCP P99.9 ms"],g.flatMap(([k,ds])=>ds.map(r=>[k+"/"+r.rep,f(cq(r)[0],2),r.before_cutoff+"/"+r.offered,f(cq(r)[2],2)+"/"+f(cq(r)[3],2),["p95","p99","p999"].map(q=>f(pct(r,4,q))).join("/"),[1,3].map(i=>f(pct(r,i,"p999"))).join("/")])));
 write("</details>");write("");write("复算命令为 `node tables.mjs`。各轮原始 JSONL 与对应的 manifest 保留 ELF 摘要、启动参数与计量时钟频率。");return md.join("\n")+"\n";
}
process.stdout.write(renderTables(data));
