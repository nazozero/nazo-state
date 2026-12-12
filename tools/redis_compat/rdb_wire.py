"""Small independent readers for validating opaque RDB test payloads."""
import struct


def crc64(raw):
    crc = 0
    for byte in raw:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ (0x95AC9329AC4BC9B5 if crc & 1 else 0)
    return crc


class Reader:
    def __init__(self, raw):
        self.raw = memoryview(raw)
        self.position = 0

    def take(self, size):
        assert 0 <= size <= len(self.raw) - self.position, 'truncated RDB payload'
        result = bytes(self.raw[self.position:self.position + size])
        self.position += size
        return result

    def length(self):
        first = self.take(1)[0]
        if first < 64:
            return first
        if first < 128:
            return ((first & 63) << 8) | self.take(1)[0]
        assert first in (128, 129), 'encoded value used as a length'
        return int.from_bytes(self.take(4 if first == 128 else 8), 'big')

    def string(self):
        first = self.raw[self.position]
        if first < 192:
            return self.take(self.length())
        self.position += 1
        tag = first & 63
        if tag < 3:
            return str(int.from_bytes(self.take(1 << tag), 'little', signed=True)).encode()
        assert tag == 3, 'unknown RDB string encoding'
        compressed, expected = self.length(), self.length()
        source = Reader(self.take(compressed))
        output = bytearray()
        while source.position < len(source.raw):
            control = source.take(1)[0]
            if control < 32:
                output.extend(source.take(control + 1))
            else:
                length = control >> 5
                if length == 7:
                    length += source.take(1)[0]
                offset = ((control & 31) << 8) + source.take(1)[0] + 1
                assert offset <= len(output), 'invalid LZF offset'
                for _ in range(length + 2):
                    output.append(output[-offset])
            assert len(output) <= expected, 'invalid LZF output length'
        assert len(output) == expected, 'truncated LZF output'
        return bytes(output)


def payload(raw):
    assert len(raw) >= 10, 'truncated DUMP payload'
    version = int.from_bytes(raw[-10:-8], 'little')
    assert 0 < version <= 17, ('unsupported DUMP version', version)
    assert crc64(raw[:-8]) == int.from_bytes(raw[-8:], 'little'), 'invalid DUMP checksum'
    return version, Reader(raw[:-10])


def function_payload(reply):
    assert reply[0] == '$', ('FUNCTION DUMP failed', reply)
    version, reader = payload(bytes.fromhex(reply[1]))
    sources = []
    while reader.position < len(reader.raw):
        assert reader.take(1) == b'\xf5', 'unexpected FUNCTION payload opcode'
        sources.append(reader.string().hex())
    return ['$', dict(rdb_version=version, sources=sorted(sources))]


def dump(object_bytes):
    raw = object_bytes + struct.pack('<H', 17)
    return raw + struct.pack('<Q', crc64(raw))


def length(value):
    if value < 64:
        return bytes([value])
    if value < 16384:
        return struct.pack('>H', value | 0x4000)
    return bytes([128]) + struct.pack('>I', value) if value <= 0xffffffff else bytes([129]) + struct.pack('>Q', value)


def module_id(name, version):
    alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_'
    assert len(name) == 9
    value = 0
    for char in name:
        value = (value << 6) | alphabet.index(char)
    return (value << 10) | version
