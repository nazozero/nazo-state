"""Create tiny native Varisat fixtures; no SAT search or root-file writes."""
from pathlib import Path
import json


def vli(value: int) -> bytes:
    blocks = (value.bit_length() * 9) // 64
    return (((value << 1) | 1) << blocks).to_bytes(blocks + 1, "little")


directory = Path(__file__).resolve().parent
end = vli(0x9AC3391F4294C211)
fixtures = {
    "new_empty_axiom": vli(15) + vli(0) + end,
    "conflicting_new_unit_axioms": (
        vli(15) + vli(1) + vli(0)
        + vli(15) + vli(1) + vli(1) + end
    ),
    "ended_empty_prefix": end,
    "truncated_new_empty_axiom": vli(15) + vli(0),
}
for name, proof in fixtures.items():
    (directory / f"{name}.proof").write_bytes(proof)
    (directory / f"{name}.json").write_text(json.dumps({
        "model": {"slots": 4, "residues": 2, "moves": 0},
        "counts": {"canonical_singletons": False},
        "classification": "finite_unsat_with_checked_proof",
    }) + "\n")
print(json.dumps({name: {"bytes": len(proof), "hex": proof.hex()}
                  for name, proof in fixtures.items()}, indent=2))
