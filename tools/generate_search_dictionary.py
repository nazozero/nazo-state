"""Reproduce the immutable Chinese Search dictionary from the pinned reference.

This maintenance command reads committed data with git, then builds an FST in a
temporary pure Rust Cargo package. It is never invoked by a normal Cargo build.
The fst 0.4.7 package must already be present in the local Cargo cache.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
from tempfile import TemporaryDirectory
import zlib

REVISION = '2cb41792d2e075ea0950172659d47f7e074dedf2'  # RediSearch v8.12.1
HASHES = {
    'words.fst': '8876e11d93e2b320267bbcaef960d60b2575dd1cc1578eaeee6047da6e6ee8d7',
    'traditional.bin': '5e38dc082d8fdf5f814dcdbf1ec8033258045169ca70abbb7075d1cc9410344e',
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


def c_string(encoded):
    result = bytearray()
    offset = 0
    escapes = {'n': 10, 't': 9, 'r': 13, 'b': 8, 'a': 7, 'f': 12, 'v': 11}
    while offset < len(encoded):
        if encoded[offset] != '\\':
            result.append(ord(encoded[offset]))
            offset += 1
            continue
        offset += 1
        if encoded[offset] == 'x':
            result.append(int(encoded[offset + 1:offset + 3], 16))
            offset += 3
        else:
            result.append(escapes.get(encoded[offset], ord(encoded[offset])))
            offset += 1
    return result


def entries(source):
    strings = source.decode().split('const char ChineseDict[] =', 1)[1].split('\n;', 1)[0]
    compressed = b''.join(c_string(value) for value in re.findall(r'"((?:\\.|[^"\\])*)"', strings))
    if compressed[:4] != bytes(4):
        raise ValueError('unexpected dictionary format')
    data = zlib.decompress(compressed[4:])
    offset = 0
    words = {}
    while offset < len(data):
        flags = data[offset]
        offset += 1
        end = data.index(0, offset)
        word = data[offset:end]
        offset = end + 1
        if flags & 32:
            count = struct.unpack_from('>H', data, offset)[0]
            offset += 2
            for _ in range(count):
                offset = data.index(0, offset) + 1
        frequency = struct.unpack_from('>I', data, offset)[0] if flags & 64 else 0
        if flags & 64:
            offset += 4
        kind = flags & 31
        # CJK words, units, English/Chinese mixed, Chinese/English mixed,
        # and English punctuation words are the classes used by Search.
        if kind in (0, 1, 2, 3, 10):
            words[bytes([kind]) + word] = frequency
    return words


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--output', type=Path, default=Path(__file__).resolve().parents[1]
                        / 'src/native/search/text/chinese')
    args = parser.parse_args()

    def read(path):
        return subprocess.check_output(['git', '-C', str(args.source), 'show', f'{REVISION}:{path}'])

    dictionary = entries(read('deps/cndict/cndict_data.c'))
    traditional = bytearray(65536 * 2)
    for source, target in json.loads(read('deps/cndict/cn_t2s.json')).items():
        struct.pack_into('<H', traditional, ord(source) * 2, ord(target))
    with TemporaryDirectory(prefix='nazo-search-dictionary-') as temporary:
        directory = Path(temporary)
        (directory / 'src').mkdir()
        (directory / 'Cargo.toml').write_text(
            '[package]\nname="nazo-search-dictionary-builder"\nversion="0.1.0"\nedition="2024"\n'
            '[workspace]\n[dependencies]\nfst={version="=0.4.7",default-features=false}\n')
        (directory / 'src/main.rs').write_text(BUILDER)
        encoded = ''.join(f'{key.hex()}\t{frequency}\n' for key, frequency in sorted(dictionary.items()))
        subprocess.run(['cargo', 'run', '-j', '1', '--offline', '--quiet', '--manifest-path',
                        str(directory / 'Cargo.toml'), '--', str(directory / 'words.fst')],
                       input=encoded, text=True, check=True)
        artifacts = {'words.fst': (directory / 'words.fst').read_bytes(),
                     'traditional.bin': bytes(traditional)}
    for name, data in artifacts.items():
        if hashlib.sha256(data).hexdigest() != HASHES[name]:
            raise ValueError(f'unexpected generated {name} digest')
    args.output.mkdir(parents=True, exist_ok=True)
    for name, data in artifacts.items():
        (args.output / name).write_bytes(data)
    (args.output / 'LICENSE').write_bytes(read('deps/friso/LICENSE.md'))
    print(f'generated {len(dictionary)} entries from RediSearch {REVISION}')


if __name__ == '__main__':
    main()
