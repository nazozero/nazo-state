#!/usr/bin/env python3
"""Focused synthetic cases for failed-stream/large-log single-pass boundaries."""
import io
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
from hot_evidence_v1 import Evidence, file_identity, need, sha


class Model(Evidence):
    def __init__(self, values, bad=None, io_error=None):
        super().__init__()
        self.values, self.bad, self.io_error = values, bad, io_error
        self.names = tuple(sorted(values))
        self.openings = {name: 0 for name in values}
    def _expected(self, name):
        return dict(bytes=len(self.values[name]), sha256="0" * 64 if name == self.bad else sha(self.values[name]))
    def _stream(self, name):
        self.openings[name] += 1
        if name == self.io_error:
            raise OSError("synthetic CRC/read failure")
        return io.BytesIO(self.values[name])


checks = 0
negatives = []


def check(value, name):
    global checks
    checks += 1
    need(value, name)


def reject(name, fn):
    try:
        fn()
    except ValueError:
        negatives.append(name)
        check(True, name)
        return
    raise ValueError("synthetic rejection absent: " + name)


def main():
    for kind in ("hash", "io"):
        model = Model({"bad.json": b"{}", "later.log": b"retained later original"},
                      bad="bad.json" if kind == "hash" else None,
                      io_error="bad.json" if kind == "io" else None)
        reject(kind + " first failure", lambda: model.read("bad.json"))
        check(model.openings["bad.json"] == 1, kind + " first opening")
        reject(kind + " semantic retry", lambda: model.read("bad.json"))
        reject(kind + " body retry", lambda: model.body("bad.json"))
        check(model.openings["bad.json"] == 1, kind + " no second opening")
        reject(kind + " failed final inventory", model.verify_remaining)
        check(model.openings == {"bad.json": 1, "later.log": 1}, kind + " all other originals still consumed once")
        check(set(model.member_failures) == {"bad.json"} and model.member_failures["bad.json"]["complete"] is False,
              kind + " original failure retained")
        check("later.log" in model.proofs, kind + " later successful original proof preserved")
    model = Model({"long.log": b"0123456789", "short.json": b"{}"})
    model.MAX_READ = 4
    check(model.body("long.log")["sha256"] == sha(b"0123456789"), "large log can always be hashed without retention")
    check("long.log" not in model._cache, "large log is hash-only")
    reject("large semantic read remains unknown", lambda: model.read("long.log"))
    check(model.openings["long.log"] == 1, "large log not reread")
    check(model.body("short.json")["sha256"] == sha(b"{}") and model.json("short.json") == {}, "small identity-before-JSON still works")
    model.verify_remaining()
    check(model.openings == {"long.log": 1, "short.json": 1}, "large log final member verification single-pass")
    model = Model({"long.log": b"0123456789"}); model.MAX_READ = 4
    reject("bound refused before opening", lambda: model.read("long.log"))
    check(model.openings["long.log"] == 0 and not model.attempted, "semantic budget refusal did not consume original stream")
    check(model.body("long.log")["bytes"] == 10 and model.openings["long.log"] == 1, "raw inventory still possible after a semantic size refusal")
    result = dict(schema="session-g.ts-hot.evidence-focused-models.v1", all_passed=True,
        synthetic_assertions=checks, rejected_cases=len(negatives), negatives=negatives,
        no_original_artifact_read=True, no_product_execution=True, prior_200_models_not_repeated=True,
        model_source=file_identity(Path(__file__)),
        runtime_source=file_identity(Path(__file__).with_name("hot_evidence_v1.py")))
    with Path(sys.argv[1]).open("x") as stream:
        stream.write(json.dumps(result, sort_keys=True, indent=2) + "\n")
    print(json.dumps({k: result[k] for k in ("all_passed", "synthetic_assertions", "rejected_cases")}))


if __name__ == "__main__":
    main()
