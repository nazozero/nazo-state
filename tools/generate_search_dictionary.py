"""Reproduce native Chinese Search assets from their licensed upstream sources.

This maintenance tool uses immutable git revisions and an offline Rust FST
builder. Normal Cargo builds neither invoke it nor download external data.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
from tempfile import TemporaryDirectory

FRISO_REVISION = 'f10465d44bc9acaa3b84006e25c2de7eb02acc09'  # v1.6.4-release
CHARACTER_REVISION = '3d0214a5f691a06e9c8df325dcf95de30ee50331'  # TongWen Core
CHARACTER_PATH = 'dictionaries/t2s-char.json'
CHARACTER_SHA256 = '9c72e53ddc5010348cd8ab363b693a035ba8425a1e0b7f3ab94215eb8e3ee3bf'
LEXICAL_SHA256 = '845b65c692a092acb3c537a32dcc80b021c91d3f622ee542401836e7447c4076'
HASHES = {
    'words.fst': '8876e11d93e2b320267bbcaef960d60b2575dd1cc1578eaeee6047da6e6ee8d7',
    'traditional.bin': '5e38dc082d8fdf5f814dcdbf1ec8033258045169ca70abbb7075d1cc9410344e',
}
# Explicit Search compatibility substitutions in addition to the upstream
# character dictionary. These are runtime behavior rules, not a claim that
# TongWen supplies or endorses these fifteen choices.
COMPATIBILITY = {
    '¯': 'ˉ', '‥': '¨', '‧': '·', '‵': '｀', '≒': '≈',
    '≦': '≤', '≧': '≥', '╱': '／', '╲': '＼', '╴': '＿',
    '「': '「', '」': '」', '『': '‘', '』': '’', '幵': '开',
}

BUILDER = r'''
use std::io::{self, BufRead};
fn main() {
    let mut dictionary = fst::MapBuilder::memory();
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let (key, frequency) = line.split_once('\t').unwrap();
        let key: Vec<u8> = key.as_bytes().chunks_exact(2).map(|pair|
            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()).collect();
        dictionary.insert(key, frequency.parse().unwrap()).unwrap();
    }
    std::fs::write(std::env::args().nth(1).unwrap(), dictionary.into_inner().unwrap()).unwrap();
}
'''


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
                        / 'src/native/search/text/chinese')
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
    traditional = bytearray(65536 * 2)
    for source, target in characters.items():
        if len(source) != 1 or len(target) != 1:
            raise ValueError('character mapping is not scalar')
        struct.pack_into('<H', traditional, ord(source) * 2, ord(target))
    with TemporaryDirectory(prefix='nazo-search-dictionary-') as temporary:
        directory = Path(temporary)
        (directory / 'src').mkdir()
        (directory / 'Cargo.toml').write_text(
            '[package]\nname="nazo-search-dictionary-builder"\nversion="0.1.0"\nedition="2024"\n'
            '[workspace]\n[dependencies]\nfst={version="=0.4.7",default-features=false}\n')
        (directory / 'src/main.rs').write_text(BUILDER)
        subprocess.run(['cargo', 'run', '-j', '1', '--offline', '--quiet', '--manifest-path',
                        str(directory / 'Cargo.toml'), '--', str(directory / 'words.fst')],
                       input=encoded, text=True, check=True)
        artifacts = {'words.fst': (directory / 'words.fst').read_bytes(),
                     'traditional.bin': bytes(traditional)}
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
