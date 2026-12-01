"""Independently check interrupted projection followed by weighted collection and restart."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import signal
import tempfile


STAGES = ("created", "written", "file-synced", "linked", "temp-unlinked",
          "dir-synced", "reassigned", "old-unlinked", "retired")
EXPECTED = (b"hot", b"cold", None, b"anchor" * 20)
REVISIONS = (2, 1, 2, 1)
KEYS = (1, 2, 3, 4)


def put(db, keys, values):
    return db.transaction(keys, lambda _old: (values, None))


def observe(db, keep):
    values = db.transaction(KEYS, lambda values: ((keep,) * len(KEYS), values))
    revisions = tuple(db.state[k][0] if k in db.state else 0 for k in KEYS)
    return values, revisions


def names(protocol, order):
    def name(rows):
        return hashlib.sha256(protocol.encode(rows)).hexdigest() + ".obj"
    target = name(((2, 1, b"cold"), (3, 2, None)))
    for i in range(1024):
        obsolete = i.to_bytes(4, "little") * 64
        source = name(((1, 1, obsolete), (2, 1, b"cold"), (3, 2, None)))
        if (source < target) == (order == "S<T"):
            return obsolete, source, target
    raise AssertionError("could not construct both digest orderings")


def check_cut(protocol, directory, order, stage):
    obsolete, source, target = names(protocol, order)
    db = protocol.Store(directory)
    # The prior key 3 and long-lived key 4 share an object: losing the newer
    # tombstone exposes a real old value under the retained earlier version.
    put(db, (3, 4), (b"old", EXPECTED[3]))
    put(db, (1, 2, 3), (obsolete, b"cold", None))
    assert db.state[2][2] == source
    put(db, (1,), (b"hot",))
    db.close()

    child = os.fork()
    if not child:
        def cut(where):
            if where == stage:
                os.kill(os.getpid(), signal.SIGKILL)
        try:
            protocol.Store(directory).project(source, cut)
        finally:
            os._exit(2)
    _, status = os.waitpid(child, 0)
    assert os.WIFSIGNALED(status) and os.WTERMSIG(status) == signal.SIGKILL

    db = protocol.Store(directory)
    overlap = all((Path(directory) / name).exists() for name in (source, target))
    assert observe(db, protocol.KEEP) == (EXPECTED, REVISIONS)
    for round_no in (1, 2, 3):
        db.collect(weighted=True)
        assert observe(db, protocol.KEEP) == (EXPECTED, REVISIONS)
        db.close()
        db = protocol.Store(directory)
        values, revisions = observe(db, protocol.KEEP)
        if (values, revisions) != (EXPECTED, REVISIONS):
            db.close()
            return dict(overlap_at_restart=overlap, failed_after_collection=round_no,
                        cold=None if values[1] is None else values[1].decode(),
                        deleted_key=None if values[2] is None else values[2].decode(),
                        revisions=list(revisions))
    put(db, (3,), (b"reborn",))
    db.close()
    db = protocol.Store(directory)
    assert observe(db, protocol.KEEP) == ((b"hot", b"cold", b"reborn", EXPECTED[3]), (2, 1, 3, 1))
    db.close()
    return dict(overlap_at_restart=overlap, verified_collection_restart_cycles=3)


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--expect-old-failure", action="store_true")
    args = parser.parse_args()
    spec = importlib.util.spec_from_file_location("overlap_subject", args.source)
    protocol = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(protocol)
    records = []
    for order in ("S<T", "T<S"):
        for stage in STAGES:
            with tempfile.TemporaryDirectory(dir=args.directory) as directory:
                observation = check_cut(protocol, directory, order, stage)
                records.append(dict(order=order, cut=stage, **observation))
    failures = {(r["order"], r["cut"]) for r in records if "failed_after_collection" in r}
    expected = {("S<T", stage) for stage in ("linked", "temp-unlinked", "dir-synced", "reassigned")}
    if args.expect_old_failure:
        assert failures == expected, failures
        for r in records:
            if "failed_after_collection" in r:
                assert r["cold"] is None and r["deleted_key"] == "old" and r["revisions"] == [2, 0, 1, 1]
    else:
        assert not failures, failures
    print(json.dumps(dict(store_sha256=hashlib.sha256(args.source.read_bytes()).hexdigest(),
                          experiment_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                          crash="SIGKILL at each named userspace boundary, guest kernel remains alive",
                          failed_cases=len(failures), total_cases=len(records), data=records), indent=2))


if __name__ == "__main__":
    main()
