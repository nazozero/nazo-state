"""Run the unmodified rate-limit and session scripts from a NazoAuth checkout.

Requires redis-py. Two TCP endpoints must be dedicated to the comparison.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path
import redis


def scripts(root):
    base = root / "crates" / "state-store-valkey" / "src"
    found = {}
    for file in ["rate_limit.rs", "session.rs"]:
        found.update(re.findall(r'const (\w+): &str = r#"(.*?)"#;', (base / file).read_text(), re.S))
    return found


def compare(reference, candidate, source, protocol):
    prefix = f"nazo-auth-p{protocol}:"
    clients = [redis.Redis(port=p, protocol=protocol, socket_timeout=8) for p in (reference, candidate)]
    registered = [{k:c.register_script(text) for k,text in source.items()} for c in clients]
    results = []

    def observe(label, call):
        values = []
        for client, reg in zip(clients, registered):
            try:
                values.append(("success", call(client, reg)))
            except redis.RedisError as error:
                values.append((type(error).__name__, str(error)))
        results.append({"protocol":protocol,"case":label,"reference":repr(values[0]),"candidate":repr(values[1]),"equal":values[0]==values[1]})

    def run(name, keys, argv):
        observe(name, lambda _,r: r[name](keys=[prefix+k for k in keys], args=argv))

    observe("clear state", lambda c,_: c.delete(*[prefix+k for k in ["counter","old","new","future","a","b"]]))
    for name in ["counter"] * 3:
        run("INCREMENT_SCRIPT",[name],[600])
    run("CREATE_REPLACING_SESSION_SCRIPT",["old"],[b"a\0token",600])
    run("CREATE_REPLACING_SESSION_SCRIPT",["old"],["other",600])
    run("ROTATE_SESSION_SCRIPT",["old","new"],["wrong","b",600])
    run("ROTATE_SESSION_SCRIPT",["old","new"],[b"a\0token","b",600])
    run("COMPARE_AND_SET_SESSION_SCRIPT",["old"],[b"a\0token","x"])
    run("COMPARE_AND_SET_SESSION_SCRIPT",["new"],["wrong","x"])
    run("COMPARE_AND_SET_SESSION_SCRIPT",["new"],["b","c"])
    run("CREATE_REPLACING_SESSION_SCRIPT",["future","new"],["next",600])
    run("ADVANCE_UPSTREAM_SCOPE",["a","b"],[100,2000000000])
    run("CHECK_UPSTREAM_SCOPE",["a","b"],[100])
    run("CHECK_UPSTREAM_SCOPE",["a","b"],[101])
    observe("check existing keys",lambda c,_:c.mget(*[prefix+k for k in ["counter","old","new","future","a","b"]]))
    for c in clients:
        c.close()
    return results


if __name__ == "__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--reference",type=int,required=True)
    p.add_argument("--candidate",type=int,required=True)
    p.add_argument("--nazoauth",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    args=p.parse_args()
    source=scripts(args.nazoauth)
    cases=[case for v in (2,3) for case in compare(args.reference,args.candidate,source,v)]
    payload={"redis_py":redis.__version__,"sha1":{k:hashlib.sha1(v.encode()).hexdigest() for k,v in source.items()},"cases":cases}
    args.output.write_text(json.dumps(payload,indent=2)+"\n")
    print(f"{sum(row['equal'] for row in cases)}/{len(cases)} matched")
    raise SystemExit(not all(row["equal"] for row in cases))
