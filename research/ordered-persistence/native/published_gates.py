import os, subprocess, time, tempfile, pathlib, select

BASE = pathlib.Path(os.environ["DB_ROOT"])
BIN = os.environ["PROBE"]
HOOK = os.environ["HOOK"]


def check(policy, mode, op, failure):
    with tempfile.TemporaryDirectory(prefix="nazo-first-fault-", dir=BASE) as d:
        d = pathlib.Path(d)
        store = d / "store"
        store.mkdir()
        gate = d / "gate"
        fault = d / "fail"
        audit = d / "audit"
        audit.write_text("")

        def boot():
            return subprocess.Popen(
                [BIN, policy, mode, str(store), "loop"],
                stdout=subprocess.PIPE,
                stdin=subprocess.PIPE,
                stderr=subprocess.PIPE,
                bufsize=0,
                env=dict(
                    os.environ,
                    LD_PRELOAD=HOOK,
                    KIVI_AUDIT=str(audit),
                    KIVI_HOLD_FILE=str(gate),
                    KIVI_HOLD_OP=op,
                    KIVI_FAIL_FILE=str(fault),
                    KIVI_FAIL_OP=op,
                ),
            )

        p = boot()

        def line(timeout=1):
            if not select.select([p.stdout], [], [], timeout)[0]:
                return "(pending)"
            return p.stdout.readline().decode().rstrip()

        def put(msg):
            p.stdin.write((msg + "\n").encode())

        try:
            assert line() == "ready"
            put("inc")
            assert line() == "ack Ok(1)"
            gate.touch()
            put("inc")
            for i in range(200):
                if "hold(" in audit.read_text():
                    break
                time.sleep(0.004)
            else:
                raise ValueError(audit.read_text())
            put("get")
            observation = line(0.12)
            assert observation == (
                "read Ok(2)" if policy == "early" else "(pending)"
            ), observation
            if policy == "early":
                put("inc")
                for i in range(100):
                    put("get")
                    if line() == "read Ok(3)":
                        break
                    time.sleep(0.001)
                else:
                    raise RuntimeError("second write not visible")
                put("cut")
                assert line(0.10) == "(pending)"
            if failure:
                fault.touch()
            gate.unlink()
            # count outstanding responses
            answers = [line(2) for _ in range(3 if policy == "early" else 2)]
            if not failure:
                assert sorted(answers) == (
                    sorted(["ack Ok(2)", "ack Ok(3)", "cut Ok(())"])
                    if policy == "early"
                    else sorted(["read Ok(2)", "ack Ok(2)"])
                ), answers
            else:
                assert all("Err(" in x for x in answers), answers
            put("get")
            last = line()
            if failure:
                assert "Err(" in last, last
            p.kill()
            p.wait()
            fault.unlink(missing_ok=True)
            p = boot()
            assert line() == "ready"
            put("get")
            restored = line()
            expected = (
                "read Ok(1)"
                if failure and op == "write"
                else "read Ok(2)" if failure or policy == "strict" else "read Ok(3)"
            )
            assert restored == expected, (restored, expected)
            print(
                policy,
                mode,
                op,
                "fail",
                failure,
                observation,
                "|",
                answers,
                "|",
                last,
                "|",
                restored,
                flush=True,
            )
        finally:
            gate.unlink(missing_ok=True)
            p.kill()
            p.wait()


for policy in ["early", "strict"]:
    for mode, op in [("sync", "fdatasync"), ("write", "write")]:
        for failure in [False, True]:
            check(policy, mode, op, failure)
