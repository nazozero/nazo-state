"""Forward-only nested archive verification; never materialize or execute ELF bodies."""
import gzip
import hashlib
from pathlib import Path, PurePosixPath
import stat
import tarfile
import zipfile
import zlib

from contracts import require

ELFS = frozenset(('server', 'control-native-driver', 'control-wire-driver',
                  'control-commands-driver', 'wire-driver', 'commands-driver'))
MAIN_ELFS = frozenset(('server', 'control-native-driver', 'control-wire-driver'))
CHUNK = 1024 * 1024
MAX_ZIP = 512 * 1024 * 1024
MAX_INNER = 3 * 1024 * 1024 * 1024
MAX_EVIDENCE = 256 * 1024 * 1024


def canonical(name):
    path = PurePosixPath(name)
    require(name and '\\' not in name and not path.is_absolute()
            and '..' not in path.parts and str(path) == name,
            'archive path is not canonical and relative')
    return path


class DigestReader:
    """Account for every compressed byte, including gzip trailers and padding."""
    def __init__(self, stream, expected):
        self.stream, self.expected = stream, expected
        self.count, self.crc, self.digest = 0, 0, hashlib.sha256()

    def read(self, size=-1):
        data = self.stream.read(size)
        self.count += len(data)
        require(self.count <= self.expected.file_size, 'outer member exceeds its ZIP length')
        self.crc = zlib.crc32(data, self.crc)
        self.digest.update(data)
        return data

    def tell(self):
        return self.count

    def finish(self):
        while self.read(CHUNK):
            pass
        require(self.count == self.expected.file_size
                and self.crc == self.expected.CRC, 'ZIP member length or CRC differs')
        return dict(path=self.expected.filename, bytes=self.count,
                    sha256=self.digest.hexdigest(), crc32=self.crc, crc_verified=True)


def nested(stream, role, destination, elf_names):
    rows, seen, total, materialized = [], set(), 0, 0
    with gzip.GzipFile(fileobj=stream, mode='rb') as expanded:
        # r: uses this sequential gzip file directly. No tarfile gzip wrapper
        # that might stop without checking the gzip footer, and no getmembers.
        with tarfile.open(fileobj=expanded, mode='r:') as archive:
            for member in archive:
                path = canonical(member.name)
                require(member.isfile() and member.sparse is None
                        and path.parts[0] == role and len(path.parts) > 1
                        and member.name not in seen,
                        'tar member is unsafe, sparse, duplicate, or belongs to another role')
                seen.add(member.name)
                require(0 <= member.size <= 1024 * 1024 * 1024, 'tar member exceeds review budget')
                require(member.offset_data + member.size <= MAX_INNER,
                        'tar headers or body extent exceeds streaming review budget')
                total += member.size
                require(total <= MAX_INNER, 'expanded tar exceeds streaming review budget')
                is_elf = len(path.parts) == 3 and path.parts[1] == 'build' and path.name in elf_names
                target = None
                if not is_elf:
                    materialized += member.size
                    require(member.size <= 64 * 1024 * 1024 and materialized <= MAX_EVIDENCE,
                            'small evidence exceeds materialization budget')
                    target = destination.joinpath(*path.parts)
                    target.parent.mkdir(parents=True, exist_ok=True)
                h, count, magic = hashlib.sha256(), 0, b''
                with archive.extractfile(member) as source:
                    sink = target.open('xb') if target else None
                    try:
                        for chunk in iter(lambda: source.read(CHUNK), b''):
                            count += len(chunk)
                            require(count <= member.size, 'tar body exceeds declared length')
                            magic = (magic + chunk)[:4] if len(magic) < 4 else magic
                            h.update(chunk)
                            if sink:
                                sink.write(chunk)
                    finally:
                        if sink:
                            sink.close()
                require(count == member.size, 'tar member body is truncated')
                require((magic == b'\x7fELF') == is_elf, 'ELF appears outside the exact selected-role roster')
                if is_elf:
                    require(member.mode & 0o111, 'original ELF has no executable permission')
                else:
                    target.chmod(0o444)
                rows.append(dict(path=member.name, bytes=count, sha256=h.hexdigest(),
                                 kind='ELF' if is_elf else 'evidence', mode=member.mode,
                                 magic_hex=magic.hex(), materialized=not is_elf))
        # Tar stops at its first zero header. Only zero record padding may follow.
        # Reading to gzip EOF checks all gzip CRC/ISIZE trailers, including members.
        for chunk in iter(lambda: expanded.read(CHUNK), b''):
            require(expanded.tell() <= MAX_INNER, 'expanded trailing tar padding exceeds budget')
            require(not chunk.strip(b'\0'), 'nonzero bytes follow the completed tar archive')
    actual = {PurePosixPath(row['path']).name for row in rows if row['kind'] == 'ELF'}
    require(actual == elf_names and sum(row['kind'] == 'ELF' for row in rows) == len(elf_names),
            'archive does not contain exactly the selected-role ELF bodies')
    return rows, total, materialized


def verify_zip(path, role, destination, elf_names=ELFS):
    """Read every ZIP body/CRC and every tar body; retain only small raw evidence."""
    require(elf_names in (MAIN_ELFS, ELFS), 'unknown normal product ELF roster')
    destination.mkdir(parents=True, exist_ok=False)
    expected = {'artifact-' + role + '.archive.json',
                'artifact-' + role + '/ci-execution.json',
                'artifact-' + role + '.tar.gz'}
    outer, inner, seen, outer_raw = [], [], set(), {}
    total = materialized = 0
    with zipfile.ZipFile(path) as archive:
        regular = {row.filename for row in archive.infolist() if not row.is_dir()}
        require(regular == expected, 'normal artifact ZIP does not have the exact three-file roster')
        for member in archive.infolist():
            name = member.filename.rstrip('/') if member.is_dir() else member.filename
            relative = canonical(name)
            require(name not in seen, 'duplicate ZIP member')
            seen.add(name)
            mode = member.external_attr >> 16
            require(not stat.S_ISLNK(mode)
                    and stat.S_IFMT(mode) in (0, stat.S_IFDIR if member.is_dir() else stat.S_IFREG)
                    and not member.flag_bits & 1, 'unsafe or encrypted ZIP member')
            require(0 <= member.file_size <= MAX_ZIP, 'ZIP member exceeds fixed review budget')
            if member.is_dir():
                require(name == 'artifact-' + role and member.file_size == 0,
                        'unexpected ZIP directory')
            with archive.open(member) as source:
                reader = DigestReader(source, member)
                if member.filename == 'artifact-' + role + '.tar.gz':
                    inner, total, materialized = nested(reader, role, destination / 'records', elf_names)
                else:
                    require(member.file_size <= 1024 * 1024, 'outer JSON exceeds review budget')
                    data = bytearray()
                    for chunk in iter(lambda: reader.read(CHUNK), b''):
                        data.extend(chunk)
                    if not member.is_dir():
                        outer_raw[member.filename] = bytes(data)
                outer.append(reader.finish())
    return dict(schema='pr158-normal-nested-stream-integrity-r1', complete=True,
                outer=outer, inner=inner, total_inner_bytes=total,
                materialized_inner_bytes=materialized, elf_members=len(elf_names),
                gzip_crc_verified=True, tar_trailing_padding_zero=True,
                all_zip_bodies_read=True, all_tar_bodies_read=True), outer_raw
