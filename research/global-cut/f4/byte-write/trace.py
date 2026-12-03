"""Summarize traced WAL writes without storing keys, values or a large raw log."""
import collections, json, os, pathlib, re, subprocess, tempfile
p = pathlib.Path(__file__).resolve().parent
for elf, mode in (("codec","bulk"),("batch","bulk")):
    with tempfile.TemporaryDirectory(dir=p) as d:
        cmd=["strace","-fy","-qq","-s","0","-e","trace=write,writev,fdatasync",
             str(p/elf),d+"/db","8","4096","4096","64","4","1","4096","91111","false"]
        env=dict(os.environ,BYTE_PUT=mode,PANEL_FINAL_ONLY="1",PANEL_ROTATION_BYTES=str(2**40))
        child=subprocess.Popen(cmd,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        hist=collections.Counter()
        calls=collections.Counter()
        for line in child.stderr:
            if "/state.wal>" in line:
                op=re.search(r"\b(writev|write|fdatasync)\(",line)
                if op:
                    calls[op[1]]+=1
                    if op[1]=="write":
                        m=re.search(r', (\d+)\)\s*(?:=|<unfinished)',line)
                        if m: hist[int(m[1])]+=1
        out=child.stdout.read()
        assert child.wait()==0 and "verified_live_reopen\t4096" in out
        print(json.dumps(dict(elf=elf,calls=calls,write_size_histogram=hist,scope="full process including prefill and reopen")))
