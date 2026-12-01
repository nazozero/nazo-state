"""A clean-reopen payload-integrity negative control for the paired layout binary."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def first_value():
    x = 1
    value = bytearray()
    mask = (1 << 64) - 1
    for _ in range(8):
        value += x.to_bytes(8, "little")
        x ^= (x << 13) & mask
        x ^= x >> 7
        x ^= (x << 17) & mask
    return bytes(value)


def run(binary, arm, directory, phase):
    return subprocess.run(
        [binary, arm, directory, "1", "1", "64", "none", phase],
        capture_output=True, text=True,
    )


def check(binary, base, arm):
    marker = first_value()
    with tempfile.TemporaryDirectory(dir=base) as temp:
        run(binary, arm, temp, "bench").check_returncode()
        positive = run(binary, arm, temp, "recover")
        positive.check_returncode()
        assert positive.stdout.strip() == "1"
        matches = []
        for path in Path(temp).iterdir():
            data = path.read_bytes()
            if marker in data:
                assert data.count(marker) == 1
                matches.append((path, data.index(marker)))
        assert len(matches) == 1
        path, offset = matches[0]
        payload_offset = 37
        with path.open("r+b") as file:
            file.seek(offset + payload_offset)
            byte = file.read(1)
            assert len(byte) == 1
            file.seek(-1, 1)
            file.write(bytes([byte[0] ^ 1]))
            file.flush()
            os.fsync(file.fileno())

        negative = run(binary, arm, temp, "recover")
        assert negative.returncode != 0
        # The Rust negative-control assert is reached only after a successful open
        # and both full-byte application oracles; the checksum error occurs in open.
        if arm == "nazo":
            assert "journal frame checksum mismatch" in negative.stderr
            observed = "open_rejected_invalid_data_checksum"
        else:
            assert "assertion failed: check_state(&db, workers, count + 1, size)" in negative.stderr
            observed = "open_succeeded_application_oracle_failed"
        return dict(engine=arm, filename=path.name, unique_value_offset=offset,
                    payload_offset=payload_offset, xor_mask=1, clean_oracle=1,
                    rc=negative.returncode, observed=observed)


if __name__ == "__main__":
    binary = str(Path(sys.argv[1]).resolve())
    print(json.dumps({"binary_sha256": hashlib.sha256(Path(binary).read_bytes()).hexdigest(),
                      "fault": "one post-close payload bit changed in a disposable file",
                      "results": [check(binary, sys.argv[2], arm) for arm in ("nazo", "lmdb")]},
                     indent=2))
