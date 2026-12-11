#!/usr/bin/env python3
"""Verify only source identity and the neutral startup-decoder extraction."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess


BASE = "4b416d3c74691510a3a2bec69d119de93d9d2979"
CLUSTER = "crates/nazo-state-server/src/cluster.rs"
BUS = "crates/nazo-state-server/src/cluster/bus.rs"
TEST = "crates/nazo-state-server/src/cluster/bus/update_tests.rs"


def check(root: Path) -> dict:
    old = subprocess.check_output(
        ["git", "show", BASE + ":" + CLUSTER], cwd=root, text=True
    )
    new = (root / CLUSTER).read_text()
    begin = old.index("        let mut own = Node {", old.index("    pub(crate) fn open("))
    end = old.index("        let cluster = Arc::new(Self {", begin)
    decoder = old[begin:end]
    method_begin = new.index(
        "    /// Restore the same durable role and topology used by normal startup.\n"
    )
    method_end = new.index("    fn nodes(&self)", method_begin)
    state_begin = old.index("            state: Mutex::new(State {", end)
    state_end = old.index("            file: config.file.clone(),", state_begin)
    state = old[state_begin:state_end]
    restored = new[:method_begin] + new[method_end:]
    restored = restored.replace(
        "        let cluster = Arc::new(Self {",
        decoder + "        let cluster = Arc::new(Self {",
        1,
    )
    restored = restored.replace(
        "            state: Mutex::new(State::restore(&config.file, address, bus_port)?),\n",
        state,
        1,
    )
    assert restored == old, "non-neutral edits outside decoder extraction"
    decoder_begin = new.index("        let mut own = Node {", method_begin)
    decoder_end = new.index("        Ok(Self {", decoder_begin)
    assert (
        new[decoder_begin:decoder_end].replace(
            "std::fs::read(path)", "std::fs::read(&config.file)"
        )
        == decoder
    ), "decoder body changed"
    new_state = new[decoder_end:method_end]
    new_state = new_state[
        len("        Ok(Self {\n") : new_state.index("        })\n    }\n")
    ]
    old_state = state[
        len("            state: Mutex::new(State {\n") : -len("            }),\n")
    ]
    assert "".join(new_state.split()) == "".join(old_state.split())
    tests = re.findall(r"#\[test\]\s+fn (\w+)\(", (root / TEST).read_text())
    assert len(tests) == len(set(tests)) == 10
    return {
        "base": BASE,
        "restore_extraction_rest_reconstructed_byte_identical": True,
        "restore_decoder_body_identical_except_path_parameter": True,
        "state_initializer_tokens_identical": True,
        "source_sha256": {
            name: hashlib.sha256((root / name).read_bytes()).hexdigest()
            for name in (CLUSTER, BUS, TEST)
        },
        "defined_tests": ["cluster::bus::update_tests::" + name for name in tests],
        "defined_test_count": len(tests),
        "compiled": False,
        "tests_executed": False,
        "performance_executed": False,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[4])
    args = parser.parse_args()
    print(json.dumps(check(args.root), indent=2))
