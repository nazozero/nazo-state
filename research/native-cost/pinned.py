"""Generate only the pinned/warmed predicate confirmation from the original measured fixture."""
from pathlib import Path
import sys
here = Path(__file__).resolve().parent
source = (here/"probe.rs").read_text()
pin = (here/"guard.rs").read_text().split("unsafe extern",1)[1].split("fn arm",1)[0]
source = "unsafe extern"+pin+source
needle = "let mut rng = 1 + round"
assert source.count(needle)==1
source = source.replace(needle,"pin([48,49,50,379][t]); "+needle)
needle = "for filtered in if round"
assert source.count(needle)==1
source = source.replace(needle,"read::<true>(&shards,&state,&keys,round); read::<false>(&shards,&state,&keys,round); "+needle)
source = source.replace("counts();","").replace("take(r);","")
Path(sys.argv[1]).write_text(source,encoding="utf-8",newline="\n")
