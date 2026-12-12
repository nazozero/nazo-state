"""Single diagnostic ELF. try_take validates identical bytes; indexes, subscribers and expiry absent."""
import json,random,sys
from pathlib import Path
from run import run
if sys.argv[1]=='make':
    s=Path('driver.rs').read_text()
    begin=s.index('                        "take" => {')
    end=s.index('                            assert_eq!(got.as_deref()',begin)
    s=s[:begin]+'''                        "take" | "transfer" => {
                            let got=if op=="transfer" {
                                db.try_take(k, |value| nazo_state::native::decode_string(value).map(|_| ())).unwrap()
                            } else {
                                nat.getdel(k).unwrap()
                            };
'''+s[end:]
    Path("owner.rs").write_text(s)
else:
    rng=random.Random(158401)
    cases=[(n,s,256,it) for n in (1,4) for s,it in [(8,2048),(64,2048),(4096,240),(16384,60)]]
    for r in range(6):
        if r%2==0: orders={v:rng.sample(['take','transfer'],2) for v in cases}
        for v in rng.sample(cases,len(cases)):
            for name in orders[v][::-1] if r%2 else orders[v]:
                print(json.dumps(run(sys.argv[1],"owner",("native",name,*v),r,1),separators=(',',':')),flush=True)
