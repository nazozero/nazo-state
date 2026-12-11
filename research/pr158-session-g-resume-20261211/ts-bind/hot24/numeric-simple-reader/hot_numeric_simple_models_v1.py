#!/usr/bin/env python3
"""One focused reader-only check; no original ZIP, workloads or broad audit."""
import ast
import hashlib
import importlib
import json
import math
from pathlib import Path
import sys
from datetime import datetime, timezone

HERE = Path(__file__).resolve().parent
DIAG = HERE.parent / "ts-bind-hot-oracle-diagnostic-first"
PINS = {
    "hot_resp_v1.py": "0bb00ffc2bfafde42ddb2a8736f429f786acfeb1cedd79982c983f469a896aed",
    "hot_resp_numeric_simple_v2.py": "d107ab5edfabbce3d42041712be3e02ed501986d890f7392df21e0dae326844e",
    "hot_functional_v1.py": "68ccf24ccc7a968a0b355a12fe9249483df70b1baeb7be241683a2eeba3da3b6",
    "hot_functional_numeric_simple_v2.py": "cd986ee8bf64b8737f88ef20a614801828e71000b03705199421399aba8f196c",
}

def sha(body):
    return hashlib.sha256(body).hexdigest()


def main():
    destination = HERE / "numeric-simple-models-first.json"
    if destination.exists():
        raise SystemExit("first focused outcome already exists; no automatic rerun")
    report = {
        "schema": "session-g.ts-hot.numeric-simple-focused.v1",
        "started_at": datetime.now(timezone.utc).isoformat(),
        "author": "/root/twa_capacity_closeout",
        "scope": "Author focused validation of the two new reader adapters; independent static review belongs to HLL/root.",
        "cases": [], "case_failures": [], "reader_guards": 0,
        "original_zip_opened": False, "product_executed": False,
        "whole_audit_run": False, "closed_models_rerun": False,
        "remaining_oracle_verified": False,
    }
    passed = False
    try:
        for name, pin in PINS.items():
            assert sha((HERE / name).read_bytes()) == pin, name
        report["sources"] = PINS
        old_text = (HERE / "hot_resp_v1.py").read_text()
        new_text = (HERE / "hot_resp_numeric_simple_v2.py").read_text()
        old_gate = 'observed[0] in (b"$", b"=", b",", b":")'
        new_gate = 'observed[0] in (b"$", b"=", b",", b":", b"+")'
        assert old_text.count(old_gate) == new_text.count(new_gate) == 1
        assert new_text.replace(new_gate, old_gate) == old_text
        old_functional = (HERE / "hot_functional_v1.py").read_text()
        new_functional = (HERE / "hot_functional_numeric_simple_v2.py").read_text()
        assert new_functional.replace("from hot_resp_numeric_simple_v2 import ", "from hot_resp_v1 import ") == old_functional
        old_ast, new_ast = ast.parse(old_functional), ast.parse(new_functional)
        body = lambda tree: [ast.dump(x, include_attributes=False) for x in tree.body if not isinstance(x, (ast.Import, ast.ImportFrom))]
        assert body(old_ast) == body(new_ast)
        report["source_delta"] = {"numeric_marker_additions": ["+"], "functional_import_only": True,
                                  "all_functional_function_bodies_unchanged": True,
                                  "timestamp_finite_bits_and_full_raw_gates_unchanged": True}
        sys.path.insert(0, str(HERE))
        old = importlib.import_module("hot_resp_v1")
        new = importlib.import_module("hot_resp_numeric_simple_v2")
        old_fun = importlib.import_module("hot_functional_v1")
        new_fun = importlib.import_module("hot_functional_numeric_simple_v2")

        diagnostic_body = (DIAG / "diagnostic-first.json").read_bytes()
        assert sha(diagnostic_body) == "a139d0dff2e349e9f64cd57db3b04f69e69f84347eaabc6da7dc8b025303336d"
        diagnostic = json.loads(diagnostic_body)
        original = DIAG / "original/untimed/oracle/snapshots"
        capture_body = (original / "verify-samples-helper.capture.json").read_bytes()
        assert sha(capture_body) == "bf33fda82696e2cf3168548e7430f4bd07c5aca37f92d735eabfcf9fe8665101"
        capture = json.loads(capture_body)
        first = capture["requests"][0]
        start, end = first["response_start"], first["response_end"]
        assert [start, end] == diagnostic["first_reply"]["response_byte_interval"] == [0, 27655]
        raw_path = original / "verify-samples-helper.response.bin"
        assert raw_path.stat().st_size == 564846
        with raw_path.open("rb") as f:
            f.seek(start)
            raw = f.read(end - start)
        assert len(raw) == end - start
        actual_node = old.one(raw)
        expected_rows = old.point_rows("regular", 0)
        assert len(expected_rows) == 1024
        report["actual_first_reply"] = {
            "path": str(raw_path), "offset": start, "bytes_read": len(raw),
            "first_frame_sha256": sha(raw), "original_member_sha256_inherited": "21a305feabec5378cd1edc098193337a18bc5ef92799c0d74158fe45e7c39f66",
            "original_member_full_hash_recomputed": False,
            "proof_scope": "Necessary focused read of the retained local first complete response only; original full-member identity inherits the pinned diagnostic and first supplemental ledger.",
            "command": ["TS.RANGE", "g:regular:0", "-", "+"], "sample_count": 1024,
        }

        def guard(condition, message):
            report["reader_guards"] += 1
            if not condition:
                raise ValueError(message)

        def case(name, fn, expected_error=None):
            before = report["reader_guards"]
            caught = None
            try:
                fn()
            except Exception as error:
                caught = error
            ok = (caught is None) if expected_error is None else (
                isinstance(caught, ValueError) and expected_error in str(caught))
            row = {"name": name, "passed": ok, "reader_guards": report["reader_guards"] - before,
                   "expected_rejection": expected_error is not None}
            if caught is not None:
                row["observed_error"] = repr(caught)
            report["cases"].append(row)
            if not ok:
                report["case_failures"].append(row)

        stamp = 1700000000000
        def sample(value, *, timestamp=None, marker=b"+"):
            if timestamp is None:
                timestamp = (b":", str(stamp).encode())
            return (b"*", ((b"*", (timestamp, (marker, value))),))
        def check_sample(value, expected=1.25, **kw):
            new.sample_range(sample(value, **kw), [(stamp, expected)], guard)
        def bindings():
            guard(old_fun.sample_range is old.sample_range, "old Functional still imports frozen v1")
            guard(new_fun.sample_range is new.sample_range, "new Functional statically imports v2")
            guard(old.sample_range is not new.sample_range, "no runtime monkey patch")

        case("old_frozen_reader_rejects_actual_plus_first_reply", lambda: old.sample_range(actual_node, expected_rows, guard), "sample numeric reply")
        case("new_reader_accepts_actual_full_first_reply_1024_exact_samples", lambda: new.sample_range(actual_node, expected_rows, guard))
        case("static_import_keeps_old_and_new_readers_separate", bindings)
        case("simple_string_non_numeric_rejected", lambda: check_sample(b"not-a-number"), "could not convert string to float")
        case("simple_string_nan_rejected", lambda: check_sample(b"nan"), "exact finite f64 bits")
        case("simple_string_infinity_rejected", lambda: check_sample(b"inf"), "exact finite f64 bits")
        case("simple_string_one_ulp_wrong_value_rejected", lambda: check_sample(repr(math.nextafter(1.25, math.inf)).encode()), "exact finite f64 bits")
        case("simple_string_wrong_timestamp_rejected", lambda: check_sample(b"1.25", timestamp=(b":", str(stamp + 1).encode())), "exact u64 timestamp, no float conversion")
        case("simple_string_timestamp_type_not_coerced", lambda: check_sample(b"1.25", timestamp=(b"+", str(stamp).encode())), "exact u64 timestamp, no float conversion")
        case("simple_string_payload_must_remain_bytes", lambda: check_sample("1.25"), "sample numeric reply")
        case("simple_string_negative_zero_bit_preserved", lambda: check_sample(b"-0", expected=-0.0))
        case("simple_string_zero_sign_mismatch_rejected", lambda: check_sample(b"-0", expected=0.0), "exact finite f64 bits")
        case("error_reply_marker_not_admitted_as_number", lambda: check_sample(b"1.25", marker=b"-"), "sample numeric reply")
        passed = not report["case_failures"] and len(report["cases"]) == 13
    except Exception as error:
        report["setup_or_unexpected_error"] = repr(error)
    report["passed"] = passed
    report["cases_total"] = len(report["cases"])
    report["expected_rejections"] = sum(x["expected_rejection"] for x in report["cases"])
    report["finished_at"] = datetime.now(timezone.utc).isoformat()
    report["self_sha256"] = sha(Path(__file__).read_bytes())
    data = (json.dumps(report, indent=2, sort_keys=True) + "\n").encode()
    with destination.open("xb") as f:
        f.write(data)
    print(json.dumps({"path": str(destination), "bytes": len(data), "sha256": sha(data),
                      "passed": passed, "cases": report["cases_total"], "reader_guards": report["reader_guards"]}))
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
