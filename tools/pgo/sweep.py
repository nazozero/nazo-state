"""Keep the offline PGO corpus in sync with the catalog and ordered RESP cases."""
import argparse
from collections import Counter
from itertools import chain
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
CORPUS = ROOT / "tools/xtask/fixtures/sweep.resp"
sys.path.insert(0, str(ROOT / "tools/redis_compat"))
from geo_cases import cases as geo_cases
from scenarios import commands_for
from wire import frame


def generate():
    catalog = json.loads((ROOT / "crates/nazo-state-server/src/commands/catalog.json").read_bytes())
    groups = {
        "@keyspace", "@string", "@hash", "@set", "@list", "@sortedset", "@stream",
        "@bitmap", "@geo", "@hyperloglog", "@array", "@json", "@bloom", "@cuckoo",
        "@tdigest", "@topk", "@cms", "@timeseries", "@search",
    }
    blocked = {"@admin", "@dangerous", "@blocking"}
    names = {k.split("|")[0] for k, row in catalog.items()
             if (groups.intersection(row[6]) or k.startswith("v") and not row[6])
             and not blocked.intersection(row[6])
             and ("@search" not in row[6] or {"@read", "@write"}.intersection(row[6]) or k == "ft.create")
             and not k.endswith((".debug", ".loadchunk", ".scandump", ".profile"))}
    # A RESP array of eligible roots, then complete requests in dependency order.
    yield frame(sorted(names))
    seen = Counter()
    for _, args in chain(commands_for(2), geo_cases(2, 1)):
        name = str(args[0]).lower()
        if name not in names or (name != "del" and seen[name] >= 32) or len(args) > 512:
            continue
        if any(str(v).upper() == "BLOCK" for v in args):
            continue
        seen[name] += 1
        yield frame(args)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="Regenerate the checked-in corpus")
    args = parser.parse_args()
    expected = b"".join(generate())
    if args.write:
        CORPUS.parent.mkdir(exist_ok=True)
        CORPUS.write_bytes(expected)
    elif CORPUS.read_bytes() != expected:
        sys.exit("Stale PGO corpus. Run python3 -B tools/pgo/sweep.py --write")


if __name__ == "__main__":
    main()
