"""Actual loopback three-primary reference: cluster EVAL routing and execution."""
import binascii,hashlib,json,subprocess,sys,tempfile
from contextlib import ExitStack,closing
from pathlib import Path
from replica import process
from topology import free_port,wait_for,request
from wire import Connection

def run(binary,cli,redis):
    with ExitStack() as stack:
        root=Path(stack.enter_context(tempfile.TemporaryDirectory()))
        ports=[]
        for i in range(3):
            port=free_port()
            d=root/str(i)
            d.mkdir()
            extra=["--cluster-enabled","yes","--cluster-bus-port-protected-mode","no","--cluster-port",str(free_port()),"--cluster-node-timeout","1000","--cluster-config-file",str(d/"nodes.conf")]
            cmd=[binary,"--bind","127.0.0.1","--port",str(port),"--save","","--appendonly","no"] if redis else [binary,f"127.0.0.1:{port}","8"]
            process(stack,cmd+extra,d)
            wait_for(lambda: request(port,"PING")==["+","PONG"])
            ports.append(port)
        made=subprocess.run([cli,"--cluster","create",*[f"127.0.0.1:{p}" for p in ports],"--cluster-replicas","0","--cluster-yes"],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=35)
        assert made.returncode==0,made.stdout.decode()
        peers=[stack.enter_context(closing(Connection(p,2))) for p in ports]
        wait_for(lambda: all(b"cluster_state:ok" in bytes.fromhex(c.request("CLUSTER","INFO")[1]) for c in peers))
        def slot(tag):return binascii.crc_hqx(tag.encode(),0)&16383
        tag=next(f"left{n}" for n in range(500) if slot(f"left{n}")<5461)
        oth=next(f"right{n}" for n in range(500) if slot(f"right{n}")>=10923)
        k1,k2="{"+tag+"}:first","{"+tag+"}:second"
        other="{"+oth+"}:other"
        a,b,last=peers
        assert a.request("SET",k1,"1")==["+","OK"]
        assert last.request("SET",other,"far")==["+","OK"]
        results={}
        code="return {redis.call('INCR',KEYS[1]),redis.call('SET',KEYS[2],ARGV[1])}"
        results["same-slot"]=a.request("EVAL",code,2,k1,k2,b"value\0\xff")
        results["cached"]=a.request("EVALSHA",hashlib.sha1(code.encode()).hexdigest(),2,k1,k2,b"next\0\xff")
        results["crossslot"]=a.request("EVAL","redis.call('SET',KEYS[1],'not-admitted');redis.call('SET',KEYS[2],'not-admitted');return 1",2,k1,other)
        results["remote-after-crossslot"]=last.request("GET",other)
        assert results["remote-after-crossslot"]==["$","666172"]
        moved=b.request("EVAL_RO","return redis.call('GET',KEYS[1])",1,k1)
        results["moved"]=[moved[0],moved[1].split()[:2]]
        results["empty"]=a.request("EVAL","return 8",0)
        read="return {redis.call('GET',KEYS[1]),redis.call('GET',KEYS[2])}"
        results["read"]=a.request("EVAL_RO",read,2,k1,k2)
        results["cached-read"]=a.request("EVALSHA_RO",hashlib.sha1(read.encode()).hexdigest(),2,k1,k2)
        def execute(*commands):
            assert a.request("MULTI")==["+", "OK"]
            admitted=[a.request(*cmd) for cmd in commands]
            return admitted, a.request("EXEC")
        results["exec-ordered"]=execute(
            ("SET", k1, "10"),
            ("EVAL", "return redis.call('INCR',KEYS[1])", 1, k1),
            ("GET", k1),
        )
        results["exec-cached-read"]=execute(
            ("EVALSHA_RO", hashlib.sha1(read.encode()).hexdigest(), 2, k1, k2),
            ("EVAL_RO", "return 7", 0),
        )
        queued, executed=execute(
            ("EVAL", "redis.call('INCR',KEYS[1]);error('txn-prefix')", 1, k1),
            ("GET", k1),
        )
        results["exec-error-prefix"]=[queued, "txn-prefix" in str(executed), a.request("GET", k1)]
        local_other=next(f"local{n}" for n in range(500) if slot(f"local{n}")<5461 and slot(f"local{n}")!=slot(tag))
        queued, executed=execute(
            ("SET", k1, "not-committed"),
            ("EVAL", "return redis.call('GET',KEYS[1])", 1, "{"+local_other+"}:local"),
        )
        if executed[0]=="-":
            executed=["-",executed[1].split()[0]]
        results["exec-crossslot"]=[queued, executed, a.request("GET",k1)]
        results["undeclared"]=a.request("EVAL_RO","local e=redis.pcall('GET',ARGV[1]);return e.err and 1 or 0",1,k1,other)
        turn=a.request("EVAL","redis.call('INCR',KEYS[1]);error('committed prefix')",1,k1)
        results["prefix"]=[turn[0],"committed prefix" in turn[1]]
        results["after-prefix"]=a.request("GET",k1)
        source_id=bytes.fromhex(a.request("CLUSTER","MYID")[1]).decode()
        target_id=bytes.fromhex(b.request("CLUSTER","MYID")[1]).decode()
        assert b.request("CLUSTER","SETSLOT",slot(tag),"IMPORTING",source_id)==["+","OK"]
        assert a.request("CLUSTER","SETSLOT",slot(tag),"MIGRATING",target_id)==["+","OK"]
        absent="{"+tag+"}:absent"
        asked=a.request("EVAL_RO","return redis.call('EXISTS',KEYS[1])",1,absent)
        results["ask"]=[asked[0],asked[1].split()[:2]] if asked[0]=="-" else asked
        mixed=a.request("EVAL_RO","return 1",2,k1,absent)
        results["tryagain"]=[mixed[0],mixed[1].split()[0]] if mixed[0]=="-" else mixed
        assert a.request("MULTI")==["+", "OK"]
        rejected=a.request("EVAL_RO","return 0",1,absent)
        aborted=a.request("EXEC")
        results["exec-asking"]=[rejected[1].split()[:2],aborted[1].split()[:1]]
        assert b.request("ASKING")==["+","OK"]
        results["on-importer"]=b.request("EVAL_RO","return redis.call('EXISTS',KEYS[1])",1,absent)
        if "--header" in sys.argv:
            disabled = "#!lua flags=no-cluster,no-writes\nreturn 43"
            allowed = "#!lua flags=no-writes\nreturn 47"
            direct = a.request("EVAL_RO", disabled, 1, k1)
            assert direct == ["-","ERR Can not run script on cluster, 'no-cluster' flag is set."], direct
            results["header-no-cluster-direct"] = direct
            results["header-no-writes"] = a.request("EVAL_RO", allowed, 1, k1)
            assert results["header-no-writes"] == [":", "47"]
            loaded = a.request("SCRIPT", "LOAD", disabled)
            assert loaded[0] == "$", loaded
            queued = execute(("EVALSHA_RO", bytes.fromhex(loaded[1]), 1, k1), ("EVAL_RO", allowed, 1, k1))
            results["header-no-cluster-queued"] = queued
            assert queued[1] == ["*", [direct, [":", "47"]]], queued
        if "--function-flags" in sys.argv:
            source = """#!lua name=localflag
redis.register_function{function_name='local_only', flags={'no-cluster','no-writes'}, callback=function(k) return 71 end}
"""
            loaded = a.request("FUNCTION", "LOAD", source)
            assert loaded == ["$", b"localflag".hex()], loaded
            listed = a.request("FUNCTION", "LIST", "LIBRARYNAME", "localflag")
            assert listed[0] == "*", listed
            results["function-local-flag-list"] = listed
            result = a.request("FCALL_RO", "local_only", 1, k1)
            assert result == ["-", "ERR Can not run script on cluster, 'no-cluster' flag is set."], result
            results["function-no-cluster-direct"] = result
            queued = execute(("FCALL_RO", "local_only", 1, k1), ("EVAL_RO", "return 59", 1, k1))
            assert queued[1] == ["*", [result, [":", "59"]]], queued
            results["function-no-cluster-queued"] = queued
        if "--functions" in sys.argv:
            source = """#!lua name=fcroute
redis.register_function('turn', function(k) return redis.call('INCR',k[1]) end)
redis.register_function{function_name='view', flags={'no-writes'},callback=function(k) return redis.call('GET',k[1]) end}
"""
            results["function-load-a"] = a.request("FUNCTION", "LOAD", source)
            results["function-local-catalog"] = last.request("FCALL_RO","view",1,other)
            results["function-call"] = a.request("FCALL","turn",1,k1)
            moved = b.request("FCALL_RO","view",1,k1)
            results["function-moved"] = [moved[0], moved[1].split()[:2]]
            results["function-crossslot"] = a.request("FCALL","turn",2,k1,other)
            results["function-exec"] = execute(("FCALL","turn",1,k1), ("FCALL_RO","view",1,k1))
            cross_queue, cross_reply = execute(("FCALL","turn",1,k1), ("GET",other))
            assert cross_queue[1] == ["-", f"MOVED {slot(oth)} 127.0.0.1:{ports[2]}"], cross_queue
            results["function-exec-cross"] = [cross_queue[0], cross_queue[1][1].split()[:2], cross_reply]
            assert results["function-load-a"] == ["$", b"fcroute".hex()], results
            assert results["function-local-catalog"] == ["-", "ERR Function not found"], results
        return results

if __name__=="__main__":
    ref=run(sys.argv[1],sys.argv[2],True)
    candidate=run(sys.argv[3],sys.argv[2],False)
    print(json.dumps(dict(reference=ref,candidate=candidate),indent=2))
    assert ref==candidate
