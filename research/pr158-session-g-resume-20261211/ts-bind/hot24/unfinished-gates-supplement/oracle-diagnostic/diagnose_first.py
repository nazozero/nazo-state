#!/usr/bin/env python3
"""One bounded original-oracle diagnosis; never calls a full auditor."""
from pathlib import Path
import datetime as dt
import hashlib
import json
import math
import struct
import sys
import zipfile

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
PREP = HERE.parent / "ts-bind-hot-reader-preparation"
PLAN = "0ed7d023d84c5bd4b8959e50b4bfdc21123a7838c127198114f29226363d1b96"

def sha(raw): return hashlib.sha256(raw).hexdigest()
def now(): return dt.datetime.now(dt.timezone.utc).isoformat()
def put(path, value):
    with path.open("x") as f:
        json.dump(value, f, sort_keys=True, indent=2, allow_nan=False)
        f.write("\n")
def require(value, label):
    if not value: raise ValueError(label)
def stat(path):
    x=path.stat()
    return dict(size=x.st_size,mtime_ns=x.st_mtime_ns,ctime_ns=x.st_ctime_ns,device=x.st_dev,inode=x.st_ino)

def main():
    raw=(HERE/"read-plan.json").read_bytes()
    require(sha(raw)==PLAN,"exact diagnostic read plan")
    plan=json.loads(raw); archive=Path(plan["archive"]["path"])
    report=dict(schema="session-g.ts-hot.oracle-first-diagnostic.v1",started_at=now(),read_plan_sha256=PLAN,
        diagnostic_source_sha256=sha(Path(__file__).read_bytes()),original_archive=plan["archive"],
        whole_archive_hash_recomputed=False,whole_member_scan=False,source_ELF_or_metrics_reverified=False,
        data_reads=[],complete=False,original_first_or_supplement_report_modified=False)
    initial=stat(archive);require(initial["size"]==plan["archive"]["bytes"],"unchanged original archive size")
    with (HERE/"reads.jsonl").open("x") as ledger:
        def event(value):
            ledger.write(json.dumps(dict(at_utc=now(),**value),sort_keys=True)+"\n");ledger.flush()
        try:
            with zipfile.ZipFile(archive) as z:
                require(len(plan["members"])==3 and sum(x["bytes"] for x in plan["members"])==572362,"three exact bounded bodies")
                for row in plan["members"]:
                    info=z.getinfo(row["member"])
                    require(info.filename==row["member"] and info.file_size==row["bytes"],"exact selected original member metadata")
                    dest=HERE/"original"/row["member"]
                    dest.parent.mkdir(parents=True,exist_ok=True)
                    digest=hashlib.sha256();size=0
                    event(dict(event="selected_member_started",expected=row,zip_crc32=info.CRC))
                    with z.open(info) as src,dest.open("xb") as dst:
                        while block:=src.read(65536):
                            size+=len(block);require(size<=row["bytes"],"selected member bounded size")
                            digest.update(block);dst.write(block)
                    require(size==row["bytes"] and digest.hexdigest()==row["sha256"],"selected original full SHA/size")
                    proof=dict(member=row["member"],bytes=size,sha256=digest.hexdigest(),zip_crc32=info.CRC,
                        original_CRC_checked_now=True,original_EOF_now=True,retained=str(dest),
                        first_supplement_ledger_line=row["supplement_ledger_complete_line"])
                    report["data_reads"].append(proof)
                    event(dict(event="selected_member_complete",**proof))
            require(stat(archive)==initial,"original archive unchanged during bounded diagnosis")
            for name,expected in [("hot_resp_v1.py","0bb00ffc2bfafde42ddb2a8736f429f786acfeb1cedd79982c983f469a896aed"),("hot_evidence_v1.py","cca917cfcce749f9fe94f625c680d0ed5b42f2f9440c560243920042a63a1c14")]:
                require(sha((PREP/name).read_bytes())==expected,"frozen structural decoder dependency")
            sys.path.insert(0,str(PREP))
            from hot_resp_v1 import frames,words,point_rows,sample_range
            stem=HERE/"original/untimed/oracle/snapshots/verify-samples-helper"
            cap=json.loads(Path(str(stem)+".capture.json").read_text())
            rq=Path(str(stem)+".request.bin").read_bytes();rp=Path(str(stem)+".response.bin").read_bytes()
            requests,replies=frames(rq),frames(rp)
            require(len(requests)==len(replies)==len(cap["requests"])==32,"exact helper request/reply sequence count")
            first_query=[x.decode("ascii") for x in words(requests[0][2])]
            require(first_query==["TS.RANGE","g:regular:0","-","+"],"first actual query identity")
            fs,fe,node=replies[0]; row=node[1][0];timestamp,observed=row[1]
            expected=point_rows("regular",0)
            actual=observed[1]
            bits=lambda n:struct.pack("<d",n).hex()
            old_error=None
            try: sample_range(node,expected,require)
            except Exception as exc:old_error=repr(exc)
            report["first_reply"]={"request_words":first_query,"helper_row":cap["requests"][0],
                "request_byte_interval":list(requests[0][:2]),"response_byte_interval":[fs,fe],
                "response_shape":{"marker":node[0].decode("ascii"),"rows":len(node[1])},
                "first_timestamp":{"marker":timestamp[0].decode("ascii"),"payload_ascii":timestamp[1].decode("ascii"),"expected_u64":expected[0][0]},
                "first_value":{"marker":observed[0].decode("ascii"),"payload_type":type(actual).__name__,"payload_ascii":actual.decode("ascii"),"python_float_finite":math.isfinite(float(actual)),"actual_f64_le_hex":bits(float(actual)),"expected_f64_le_hex":bits(expected[0][1])},
                "frozen_sample_range_error":old_error,"old_numeric_allowed_markers":["$","=",",",":"],
                "first_error_location":"hot_resp_v1.py:150 via hot_functional_v1.py:211/251"}
            report["diagnosis"]="Original first value is a RESP simple-string numeric payload. Frozen framing decodes it, but frozen sample_range's marker whitelist rejects it before float/finiteness/bit comparison. Only this precise first sample and unchanged original sequence boundaries were diagnosed; the standalone oracle and downstream TS evidence remain incomplete."
            report["complete"]=True
        except BaseException as exc:
            report["error"]=type(exc).__name__+": "+str(exc)
            event(dict(event="diagnostic_failed",error=report["error"]))
        finally:
            report["finished_at"]=now()
            report["total_original_body_bytes"]=sum(x["bytes"] for x in report["data_reads"])
            put(HERE/"diagnostic-first.json",report)
    print(json.dumps({"complete":report["complete"],"members":len(report["data_reads"]),"bytes":report["total_original_body_bytes"],"first_reply":report.get("first_reply"),"error":report.get("error")}))
    return 0 if report["complete"] else 1

if __name__=="__main__":raise SystemExit(main())
