"""Reproduce native Chinese Search assets from their licensed upstream sources.

This maintenance tool uses immutable git revisions and Python only. Normal Cargo
builds neither invoke it nor download external data.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess

FRISO_REVISION = 'f10465d44bc9acaa3b84006e25c2de7eb02acc09'  # v1.6.4-release
CHARACTER_REVISION = '3d0214a5f691a06e9c8df325dcf95de30ee50331'  # TongWen Core
CHARACTER_PATH = 'dictionaries/t2s-char.json'
CHARACTER_SHA256 = '9c72e53ddc5010348cd8ab363b693a035ba8425a1e0b7f3ab94215eb8e3ee3bf'
LEXICAL_SHA256 = '845b65c692a092acb3c537a32dcc80b021c91d3f622ee542401836e7447c4076'
HASHES = {
    'words.bin': 'd3ea4a4b6fcedda39d3c2568b677030cb6acee36611d5cc8bef43b73a0596988',
    'traditional.bin': 'cc0299703273a345bd7021dee8f2b51df30f8d6bf00c76fad7deb6ea71a5218d',
}
# Explicit Search compatibility substitutions in addition to the upstream
# character dictionary. These are runtime behavior rules, not a claim that
# TongWen supplies or endorses these fifteen choices.
COMPATIBILITY = {
    '¯': 'ˉ', '‥': '¨', '‧': '·', '‵': '｀', '≒': '≈',
    '≦': '≤', '≧': '≥', '╱': '／', '╲': '＼', '╴': '＿',
    '「': '「', '」': '」', '『': '‘', '』': '’', '幵': '开',
}

def pages(entries, width):
    """BMP two-level table, page zero shared by all absent high bytes."""
    table = {bytes(256 * width): 0}
    index = bytearray()
    for start in range(0, 65536, 256):
        page = b''.join(entries.get(i, 0).to_bytes(width, 'little')
                        for i in range(start, start + 256))
        index.append(table.setdefault(page, len(table)))
    return index + b''.join(table)


def lexicon(dictionary):
    # Index CJK words by first scalar. Other classes use their reserved
    # class number as bucket and retain the exact UTF-8 query bytes.
    groups = {}
    for key, frequency in dictionary.items():
        kind, word = key[0], key[1:]
        if kind == 0:
            text = word.decode()
            bucket = ord(text[0])
            assert bucket > 10 and all(ord(c) <= 65535 for c in text)
            word = text[1:].encode('utf-16be')
        else:
            bucket = kind
            assert 0 < kind <= 10 and word
        assert bool(frequency) == (not word)
        groups.setdefault(bucket, {})[word] = frequency
    offsets = {}
    data = bytearray(b'\0')
    for bucket, words in sorted(groups.items()):
        offsets[bucket] = len(data)
        frequency = words.pop(b'', 0)
        stride = 2 if bucket > 10 else 1
        maximum = max(map(len, words), default=0)
        data.extend(struct.pack('<IB', frequency, maximum))
        for length in range(stride, maximum + 1, stride):
            suffixes = sorted(k for k in words if len(k) == length)
            data.extend(struct.pack('<H', len(suffixes)))
            data.extend(b''.join(suffixes))
    index = pages(offsets, 4)
    return struct.pack('<I', len(index)) + index + data


def read(repository, revision, path):
    return subprocess.check_output(['git', '-C', str(repository), 'show', f'{revision}:{path}'])


def lexical_entries(repository):
    root = 'vendors/dict/UTF-8/'
    kinds = {'__LEX_CJK_WORDS__': 0, '__LEX_CJK_UNITS__': 1,
             '__LEX_ECM_WORDS__': 2, '__LEX_CEM_WORDS__': 3, '__LEX_ENPUN_WORDS__': 10}
    configuration = read(repository, FRISO_REVISION, root + 'friso.lex.ini').decode()
    words = {}
    for group, body in re.findall(r'(__\w+__)\s*:\s*\[([^\]]*)\]', configuration):
        if group not in kinds:
            continue
        for filename in re.findall(r'^\s*([^#\s]+\.lex)\s*;', body, re.M):
            for line in read(repository, FRISO_REVISION, root + filename).splitlines():
                parts = line.strip().split(b'/')
                if not parts[0]:
                    continue
                frequency = int(parts[2]) if len(parts) > 2 else 0
                words[bytes([kinds[group]]) + parts[0]] = frequency
    return words


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--friso-source', required=True, type=Path)
    parser.add_argument('--character-source', required=True, type=Path)
    parser.add_argument('--output', type=Path, default=Path(__file__).resolve().parents[1]
                        / 'crates/nazo-state/src/native/search/text/chinese')
    args = parser.parse_args()
    dictionary = lexical_entries(args.friso_source)
    encoded = ''.join(f'{key.hex()}\t{frequency}\n' for key, frequency in sorted(dictionary.items()))
    if len(dictionary) != 185370 or hashlib.sha256(encoded.encode()).hexdigest() != LEXICAL_SHA256:
        raise ValueError('unexpected lexical dictionary')
    raw = read(args.character_source, CHARACTER_REVISION, CHARACTER_PATH)
    if hashlib.sha256(raw).hexdigest() != CHARACTER_SHA256:
        raise ValueError('unexpected TongWen character dictionary')
    characters = json.loads(raw)
    if characters.keys() & COMPATIBILITY.keys():
        raise ValueError('compatibility rules unexpectedly overlap the source dictionary')
    characters.update(COMPATIBILITY)
    traditional = pages({ord(k): ord(v) for k, v in characters.items()}, 2)
    artifacts = {'words.bin': lexicon(dictionary), 'traditional.bin': traditional}
    for name, data in artifacts.items():
        if hashlib.sha256(data).hexdigest() != HASHES[name]:
            raise ValueError(f'unexpected generated {name} digest')
    artifacts['LICENSE'] = read(args.friso_source, FRISO_REVISION, 'LICENSE.md')
    artifacts['LICENSE-TONGWEN'] = read(args.character_source, CHARACTER_REVISION, 'LICENSE')
    args.output.mkdir(parents=True, exist_ok=True)
    for name, data in artifacts.items():
        (args.output / name).write_bytes(data)
    print(f'generated {len(dictionary)} words and {len(characters)} character mappings; output SHA-256 verified')


if __name__ == '__main__':
    main()
