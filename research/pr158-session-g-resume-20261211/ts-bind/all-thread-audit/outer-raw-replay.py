"""Second, independent inventory/event model for the fixed private allocation facet.
It derives live counters from ownership operations and checks them against each
raw phase; it never reads producer audit.json or all-pair-phases.json as evidence.
"""
import hashlib
import json

U64=(1<<64)-1
LEDGER=131072
EVENTS=32768
PHASES=("before-runtime-construction","runtime-constructed","bound-no-queue", "four-workers-at-entry-gate", "four-private-error-task-callbacks-complete-retained", "replies-delivered-tasks-released", "owners-dropped-four-worker-tids-gone")
LAYOUT=("coordinator_size","coordinator_alignment","waiters_size","waiters_alignment", "receiver_payload_size","receiver_payload_alignment","parent_coordinator_model_size")
COUNTERS=("alloc_calls","zeroed_calls","realloc_calls","dealloc_calls", "requested_alloc_bytes","requested_realloc_bytes","successful_alloc_bytes", "freed_bytes","failed_allocs","failed_reallocs","new_live_bytes","new_peak_bytes", "product_new_live_bytes","product_new_peak_bytes","preexisting_freed_bytes", "preexisting_realloc_growth","preexisting_realloc_shrink","observer_alloc_calls", "observer_requested_bytes")
STORAGE=("ledger_static_bytes","lock_static_bytes","observer_tls_payload_bytes_per_initialized_thread", "ledger_slot_capacity","ledger_slot_bytes","trace_event_capacity","trace_event_bytes", "trace_heap_capacity_bytes","initial_snapshot_capacity","initial_snapshot_slot_bytes", "initial_snapshot_heap_capacity_bytes","trace_buffer_pointer","initial_snapshot_buffer_pointer")
SLOT={"pointer","size","align","epoch","observer","state"}
EVENT={"operation","pointer","result","size","requested","align","observer"}


def canonical(value):
    return json.dumps(value,sort_keys=True,separators=(",",":")).encode()


def replay(value, check):
    def integer(n,label):
        check(type(n) is int and 0<=n<=U64,"usize integer: "+label)
    def layout(size,align):
        integer(size,"layout size"); integer(align,"layout align")
        check(size>0 and align>0 and align&(align-1)==0,"positive size and power-of-two alignment")
    complete=value.get("schema")=="session-g.ts-bind.private-error-task-allocation-fixture.v1"
    aborted=value.get("schema")=="session-g.ts-bind.private-error-task-allocation-abort.v1"
    check(complete or aborted,"exact complete/aborted private-facet schema")
    raw=value["raw_trace"]
    check(type(raw) is dict and set(raw)=={"baseline","events"},"original complete inventory/event keys")
    initial,events=raw["baseline"],raw["events"]
    check(type(initial) is list and type(events) is list,"inventory and events are ordered lists")
    check(len(initial)<=LEDGER and len(events)<=EVENTS,"frozen inventory/event capacity")
    live={}
    counters={k:0 for k in COUNTERS}
    counters.update(epoch=1,raw_events=0,start_total_live=0,total_live=0,peak_total_live=0,live_slots=0,peak_live_slots=0,errors=0)
    def replace(pointer, row):
        old=live.pop(pointer,None) if pointer else None
        for slot,sign in ((old,-1),(row,1)):
            if slot is None: continue
            counters["total_live"]+=sign*slot["size"]
            if slot["epoch"]==1:
                counters["new_live_bytes"]+=sign*slot["size"]
                if not slot["observer"]: counters["product_new_live_bytes"]+=sign*slot["size"]
        if row is not None:
            check(row["pointer"] not in live,"live pointer alias absent")
            live[row["pointer"]]=row
        counters["live_slots"]=len(live)
        for peak,current in (("peak_total_live","total_live"),("new_peak_bytes","new_live_bytes"),("product_new_peak_bytes","product_new_live_bytes"),("peak_live_slots","live_slots")):
            counters[peak]=max(counters[peak],counters[current])
    for row in initial:
        check(type(row) is dict and set(row)==SLOT,"exact baseline slot schema")
        for key in SLOT-{"observer"}:integer(row[key],"baseline "+key)
        check(type(row["observer"]) is bool,"baseline birth observer bool")
        layout(row["size"],row["align"])
        check(row["state"]==1 and row["epoch"]==0,"original inventory birth epoch zero")
        check(row["pointer"]>0 and row["pointer"]%row["align"]==0,"non-null aligned inventory pointer")
        replace(0,dict(row))
    counters["start_total_live"]=counters["total_live"]
    initial_map={x["pointer"]:x for x in initial}
    if complete:
        stages=value["phases"]
        check([x["name"] for x in stages]==list(PHASES),"all seven exact private lifecycle phases")
        snapshots=[x["raw"] for x in stages]
        check(snapshots[0]["raw_events"]==0,"epoch starts before the first event")
    else:
        check(value.get("complete") is False and value.get("worker_exit_verified") is False,"abort cannot claim completion or worker exit")
        snapshots=[value["raw_at_abort"]]
    boundary=-1
    verified=[]
    def apply(event):
        check(type(event) is dict and set(event)==EVENT,"exact original event schema")
        for key in EVENT-{"observer"}:integer(event[key],"event "+key)
        check(type(event["observer"]) is bool,"current observer is bool")
        op,pointer,result,size,requested,align,observer=(event[k] for k in ("operation","pointer","result","size","requested","align","observer"))
        check(op in (1,2,3,4),"known operation")
        layout(size,align)
        counters["raw_events"]+=1
        if op in (1,2):
            check(pointer==0 and requested==size,"new allocation shape")
            counters["alloc_calls"]+=1
            counters["zeroed_calls"]+=int(op==2)
            counters["requested_alloc_bytes"]+=size
            if observer:
                counters["observer_alloc_calls"]+=1
                counters["observer_requested_bytes"]+=size
            if not result:
                counters["failed_allocs"]+=1
                return
            check(result%align==0,"aligned new allocation")
            replace(0,dict(pointer=result,size=size,align=align,epoch=1,observer=observer,state=1))
            counters["successful_alloc_bytes"]+=size
        else:
            check(pointer in live,"free/resize references actual live allocation")
            old=live[pointer]
            check(old["size"]==size and old["align"]==align,"original free/resize layout")
            if op==3:
                check(requested==result==0,"deallocation has no new allocation")
                counters["dealloc_calls"]+=1
                counters["freed_bytes"]+=size
                if old["epoch"]==0:counters["preexisting_freed_bytes"]+=size
                replace(pointer,None)
            else:
                check(requested>0,"reallocation requested positive size")
                counters["realloc_calls"]+=1
                counters["requested_realloc_bytes"]+=requested
                if observer:counters["observer_requested_bytes"]+=requested
                if not result:
                    counters["failed_reallocs"]+=1
                    return
                check(result%align==0,"aligned successful realloc")
                if old["epoch"]==0:
                    counters["preexisting_realloc_growth"]+=max(0,requested-size)
                    counters["preexisting_realloc_shrink"]+=max(0,size-requested)
                replace(pointer,dict(old,pointer=result,size=requested))
        check(counters["peak_live_slots"]<=LEDGER,"peak ownership never exceeds ledger")
    for snap in snapshots:
        check(type(snap) is dict and set(snap)==set(counters),"exact snapshot fields")
        for key,n in snap.items():integer(n,"snapshot "+key)
        limit=snap["raw_events"]
        check(boundary<=limit<=len(events),"ordered original snapshot event indices")
        check(snap["errors"]==0,"instrumented invalid/error prefix retained, never accepted")
        while counters["raw_events"]<limit:apply(events[counters["raw_events"]])
        # A second direct inventory sum catches mistakes in incremental accounting.
        sums=(sum(x["size"] for x in live.values()),sum(x["size"] for x in live.values() if x["epoch"]==1),sum(x["size"] for x in live.values() if x["epoch"]==1 and not x["observer"]))
        check(sums==(counters["total_live"],counters["new_live_bytes"],counters["product_new_live_bytes"]),"direct inventory sums agree at every phase")
        for key,n in counters.items():
            integer(n,"independent "+key)
            check(snap[key]==n,"independently replayed snapshot "+key)
        verified.append(dict(counters));boundary=limit
    check(counters["raw_events"]==len(events),"no omitted or trailing events")
    check(counters["peak_live_slots"]<=LEDGER,"all live inventories within frozen ledger")
    storage=value["instrumentation_storage"]
    check(type(storage) is dict and set(storage)==set(STORAGE),"exact metadata payload inventory")
    for key,n in storage.items():integer(n,"instrument payload "+key)
    check(storage["ledger_slot_capacity"]==LEDGER and storage["trace_event_capacity"]==EVENTS,"fixed original instrument capacities")
    check(storage["ledger_slot_bytes"]>0 and storage["trace_event_bytes"]>0 and storage["initial_snapshot_slot_bytes"]==storage["ledger_slot_bytes"],"nonzero Rust element payload sizes")
    check(storage["ledger_static_bytes"]>=LEDGER*storage["ledger_slot_bytes"] and storage["lock_static_bytes"]>0 and storage["observer_tls_payload_bytes_per_initialized_thread"]>0,"nonempty static/TLS bookkeeping payload")
    check(0<storage["initial_snapshot_capacity"]<=LEDGER and len(initial)<=storage["initial_snapshot_capacity"],"initial snapshot capacity covers inventory")
    check(storage["trace_buffer_pointer"]!=storage["initial_snapshot_buffer_pointer"],"independent live trace/inventory buffers")
    for prefix,capacity,item in (("trace",EVENTS,storage["trace_event_bytes"]),("initial_snapshot",storage["initial_snapshot_capacity"],storage["initial_snapshot_slot_bytes"])):
        pointer=storage[prefix+"_buffer_pointer"]
        check(storage[prefix+"_heap_capacity_bytes"]==capacity*item,"actual buffer capacity product")
        check(pointer in initial_map and initial_map[pointer]["size"]==capacity*item,"buffer was recorded before epoch")
        check(pointer in live and live[pointer]==initial_map[pointer],"buffer retains original lineage/layout to finish")
    if complete:
        for key in LAYOUT:integer(value[key],"actual type layout "+key)
        for size,align in (("coordinator_size","coordinator_alignment"),("waiters_size","waiters_alignment"),("receiver_payload_size","receiver_payload_alignment")):
            layout(value[size],value[align]);check(value[size]%value[align]==0,"actual type layout multiple of alignment")
        check(value["instrument_ledger_capacity"]==LEDGER,"fixture ledger capacity")
        check(value["allocator_system_layouts_unchanged"] is True and value["instrument_valid"] is True,"original layout/instrument guards")
        tids=value["worker_tids"]
        check(type(tids) is list and len(tids)==4 and len(set(tids))==4,"four unique original worker TIDs")
        for tid in tids:check(type(tid) is int and 0<tid<(1<<31),"positive Linux pid_t")
        check(value["worker_tids_absent_after_stop"] is True,"source-bound /proc exit guard finished")
        for key in ("engine_callbacks_entered","private_error_task_callbacks_completed"):
            integer(value[key],key);check(value[key]==4,"four private wrong-arity callbacks")
        check(counters["observer_alloc_calls"]==0 and counters["observer_requested_bytes"]==0,"no observer allocation in private epoch")
        check(value["candidate_accepted"] is False,"private facet cannot accept product")
    residuals=sorted((x for x in live.values() if x["epoch"]==1),key=lambda x:x["pointer"])
    known=sum(storage[k] for k in ("ledger_static_bytes","lock_static_bytes","trace_heap_capacity_bytes","initial_snapshot_heap_capacity_bytes"))
    return {"complete":complete,"aborted_prefix":aborted,"raw_event_rows":len(events),"initial_live_allocations":len(initial),"phase_snapshots":verified,"final_counters":dict(counters),"epoch_residuals":residuals,"residual_sha256":hashlib.sha256(canonical(residuals)).hexdigest(),"metadata":dict(storage),"known_v2_non_tls_payload_bytes":known,"physical_RSS_or_thread_stack_claimed":False,"resource_acceptance":False}
