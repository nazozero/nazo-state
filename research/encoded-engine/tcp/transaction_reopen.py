"""Verify acknowledged and torn MSET/DEL frames using real killed TCP servers.
python transaction_reopen.py SERVER_ELF EXT4_SCRATCH OUTPUT_JSON
"""
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib

from churn import service, take, verify


def header(data):
    length, inverse, crc = struct.unpack_from('<QQI', data)
    assert length ^ inverse == (1 << 64) - 1
    assert len(data) == length + 20
    assert zlib.crc32(data[20:]) == crc


def run(binary, scratch, mode):
    key_a, key_b, key_c = b'\0a', b'b' * 47, b'c' * 16
    keys = (key_a, key_b, key_c)
    initial = {key_a: (b'old-a', False), key_b: (b'old-b', False), key_c: (b'old-c', False)}
    updates = [
        ([b'MSET', key_a, b'A' * 65, key_b, b'B' * 8192], b'OK',
         {**initial, key_a: (b'A' * 65, False), key_b: (b'B' * 8192, False)}),
        ([b'MSET', key_a, b'first', key_a, b'last'], b'OK',
         {key_a: (b'last', False), key_b: (b'B' * 8192, False), key_c: (b'old-c', False)}),
        ([b'DEL', key_b, key_c], 2, {key_a: (b'last', False)}),
        ([b'DEL', key_a, key_a], 1, {}),
    ]
    with tempfile.TemporaryDirectory(dir=scratch) as temp:
        root = Path(temp)
        source = root / 'source'
        wal = source / 'state.wal'
        states = []
        with service(binary, source, mode) as (_, sock, reader):
            take(sock, reader, [([b'MSET', key_a, b'old-a', key_b, b'old-b', key_c, b'old-c'], b'OK'),
                                ([b'NZCHECKPOINT'], b'OK')])
            previous = wal.read_bytes()
            assert previous[:8] == b'NZSTATE1'
            header(previous[8:])
            states.append((len(previous), initial))
            for command, expected, model in updates:
                take(sock, reader, [(command, expected)])
                verify(sock, reader, keys, model)
                current = wal.read_bytes()
                assert current.startswith(previous)
                header(current[len(previous):])
                states.append((len(current), model))
                previous = current
        with service(binary, source, mode) as (_, sock, reader):
            verify(sock, reader, keys, states[-1][1])
        assert wal.read_bytes() == previous
        cuts = []
        for (start, old), (end, _) in zip(states, states[1:]):
            for cut in sorted({start + 1, start + 19, start + 20, (start + 20 + end) // 2, end - 1}):
                with tempfile.TemporaryDirectory(dir=root) as torn:
                    path = Path(torn)
                    path.joinpath('state.wal').write_bytes(previous[:cut])
                    with service(binary, path, mode) as (_, sock, reader):
                        verify(sock, reader, keys, old)
                    assert path.joinpath('state.wal').read_bytes() == previous[:start]
                    cuts.append(cut)
        corrupt = root / 'corrupt'
        corrupt.mkdir()
        broken = bytearray(previous)
        broken[states[-2][0] + 20] ^= 0x01
        bad_wal = corrupt / 'state.wal'
        bad_wal.write_bytes(broken)
        failed = subprocess.run([binary, '127.0.0.1:0', '4', corrupt, mode],
                                capture_output=True, timeout=10)
        assert failed.returncode != 0 and not failed.stdout
        assert bad_wal.read_bytes() == broken
    return dict(mode=mode, acked_frames=len(updates), frame_boundaries=[s[0] for s in states],
                complete_sigkill_reopen=True, torn_offsets=cuts, crc_corruption_rejected=True,
                wal_sha256=hashlib.sha256(previous).hexdigest())


if __name__ == '__main__':
    binary, scratch, output = (Path(arg).resolve() for arg in sys.argv[1:])
    receipt = dict(elf_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                   cases=[run(binary, scratch, mode) for mode in ('write', 'sync')])
    output.write_text(json.dumps(receipt, indent=2) + '\n')
