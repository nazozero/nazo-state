"""Cross-restore real Redis value encodings without equating physical diagnostics.

This exercises DUMP/RESTORE values. Global FUNCTION records and Search AUX
records have separate full synchronization tests and are not covered here.
"""
import argparse
from contextlib import ExitStack, closing
import hashlib
import json
from pathlib import Path
import tempfile

from matrix import reference
from streams import server
from wire import Connection, equivalent


def fixtures():
    key = 'rdb:fixture'
    yield 'string', [('SET', key, b'\x00\xffvalue')], [('GET', key)]
    yield 'array', [('ARSET', key, 0, '7', '-9', '1.5', 'hello', b'\x00\xff'),
                    ('ARSET', key, 4294967296, 'far'), ('ARSEEK', key, 1337)], [
        ('ARCOUNT', key), ('ARLEN', key), ('ARNEXT', key),
        ('ARMGET', key, 0, 1, 2, 3, 4, 4294967296)]
    yield 'bitmap-roaring', [('CONFIG', 'SET', 'bitmap-default-roaring', 'yes'),
                             ('SETBIT', key, 0, 1), ('SETBIT', key, 65535, 1),
                             ('SETBIT', key, 65539, 1), ('SETBIT', key, 131074, 1),
                             ('SETBIT', key, 131087, 0)], [
        ('STRLEN', key), ('GETRANGE', key, 0, 8), ('BITCOUNT', key),
        ('BITPOS', key, 1), ('BITRANGEINTARRAY', key, 0, -1, 'BIT')]
    yield 'json', [('JSON.SET', key, '$', '{"i":9007199254740993,"d":1.5,"s":"\\u0000","a":[true,false,null,{"x":"雪"}]}')], [
        ('JSON.GET', key, '$'), ('JSON.TYPE', key, '$.*'), ('JSON.ARRLEN', key, '$.a')]
    for quant in ('NOQUANT', 'Q8', 'BIN'):
        options = [] if quant == 'Q8' else [quant]
        yield 'vectorset-' + quant.lower(), [
            ('VADD', key, 'VALUES', 3, 1, 0, 0, 'first', *options, 'SETATTR', '{"label":"one"}'),
            ('VADD', key, 'VALUES', 3, 0, 1, 0, 'second', *options),
            ('VADD', key, 'VALUES', 3, 0, 0, 1, 'third', *options)], [
                ('VCARD', key), ('VDIM', key), ('VEMB', key, 'first'), ('VGETATTR', key, 'first'),
                ('VSIM', key, 'VALUES', 3, 1, 0, 0, 'WITHSCORES', 'COUNT', 3)]
    yield 'bloom', [('BF.RESERVE', key, .01, 8), ('BF.MADD', key, 'alpha', 'beta', 'alpha')], [
        ('BF.CARD', key), ('BF.MEXISTS', key, 'alpha', 'beta', 'absent')]
    yield 'cuckoo', [('CF.RESERVE', key, 16), ('CF.ADD', key, 'alpha'),
                    ('CF.ADD', key, 'alpha'), ('CF.ADD', key, 'beta'), ('CF.DEL', key, 'alpha')], [
        ('CF.COUNT', key, 'alpha'), ('CF.MEXISTS', key, 'alpha', 'beta', 'absent')]
    yield 'count-min', [('CMS.INITBYDIM', key, 8, 3), ('CMS.INCRBY', key, 'alpha', 5, 'beta', 7, 'alpha', 2)], [
        ('CMS.QUERY', key, 'alpha', 'beta', 'absent')]
    yield 'top-k', [('TOPK.RESERVE', key, 3, 16, 4, .9),
                   ('TOPK.INCRBY', key, 'alpha', 10, 'beta', 20, 'gamma', 30, 'alpha', 2)], [
        ('TOPK.QUERY', key, 'alpha', 'absent'), ('TOPK.LIST', key, 'WITHCOUNT')]
    yield 'tdigest', [('TDIGEST.CREATE', key, 'COMPRESSION', 100),
                     ('TDIGEST.ADD', key, -10, -1, 0, 1, 3, 10, 30, 100)], [
        ('TDIGEST.QUANTILE', key, 0, .5, 1), ('TDIGEST.CDF', key, 0, 10),
        ('TDIGEST.MIN', key), ('TDIGEST.MAX', key)]
    for encoding in ('UNCOMPRESSED', 'COMPRESSED'):
        yield 'timeseries-' + encoding.lower(), [
            ('TS.CREATE', key, 'ENCODING', encoding, 'RETENTION', 100000,
             'DUPLICATE_POLICY', 'SUM', 'LABELS', 'sensor', 'rdb_fixture'),
            *[('TS.ADD', key, timestamp, value) for timestamp, value in [(1000, 1.5), (2000, -2), (2000, 4), (5000, 9)]]], [
                ('TS.RANGE', key, '-', '+'), ('TS.GET', key),
                ('TS.MGET', 'FILTER', 'sensor=rdb_fixture')]
    yield 'suggestion', [('FT.SUGADD', key, 'alpha beta', 3, 'PAYLOAD', b'\x00\xff')], [
        ('FT.SUGLEN', key), ('FT.SUGGET', key, 'alpha', 'WITHSCORES', 'WITHPAYLOADS', 'MAX', 3)]


def encoded_type(raw):
    result = dict(opcode=raw[0], bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())
    if raw[0] == 7:
        index = 1
        first = raw[index]
        index += 1
        if first < 64:
            module = first
        elif first < 128:
            module = ((first & 63) << 8) | raw[index]
        elif first in (128, 129):
            width = 4 if first == 128 else 8
            module = int.from_bytes(raw[index:index+width], 'big')
        else:
            raise ValueError('invalid module ID length')
        alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_'
        result['module'] = ''.join(alphabet[(module >> (10 + 6 * shift)) & 63] for shift in reversed(range(9)))
        result['encoding'] = module & 1023
    return result


def setup(connection, commands):
    connection.request('DEL', 'rdb:fixture')
    replies = [connection.request(*command) for command in commands]
    return replies, all(reply[0] != '-' for reply in replies)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--nazo-server')
    parser.add_argument('--output', type=Path)
    parser.add_argument('--report-only', action='store_true')
    args = parser.parse_args()
    differences, types = 0, 0
    with ExitStack() as stack:
        output = stack.enter_context(args.output.open('w')) if args.output else None
        oracle = stack.enter_context(reference(args, 'distribution'))
        if args.nazo_server:
            folder = stack.enter_context(tempfile.TemporaryDirectory())
            candidate = stack.enter_context(server(args.nazo_server, Path(folder)))
        for protocol in (2, 3):
            source = stack.enter_context(closing(Connection(oracle, protocol)))
            target = stack.enter_context(closing(Connection(candidate, protocol))) if args.nazo_server else None
            for name, commands, queries in fixtures():
                prepared, ready = setup(source, commands)
                assert ready, (name, prepared)
                payload = source.request('DUMP', 'rdb:fixture')
                assert payload[0] == '$', (name, payload)
                raw = bytes.fromhex(payload[1])
                expected = [source.request(*query) for query in queries]
                row = dict(resp=protocol, type=name, wire=encoded_type(raw), expected=expected)
                types += 1
                if target:
                    assert target.request('SET', 'rdb:fixture', 'previous') == ['+', 'OK']
                    restored = target.request('RESTORE', 'rdb:fixture', 0, raw, 'REPLACE')
                    actual = [target.request(*query) for query in queries] if restored == ['+', 'OK'] else None
                    equal = actual is not None and all(equivalent('RDB value semantics', a, b)
                                                      for query, a, b in zip(queries, expected, actual, strict=True))
                    differences += not equal
                    row.update(restore=restored, actual=actual, equal=equal)
                    if actual is None:
                        row['failed_import_retained_old_value'] = target.request('GET', 'rdb:fixture') == ['$', b'previous'.hex()]
                    built, ready = setup(target, commands)
                    candidate_dump = target.request('DUMP', 'rdb:fixture') if ready else ['-', 'setup unavailable']
                    row['outbound_dump'] = encoded_type(bytes.fromhex(candidate_dump[1])) if candidate_dump[0] == '$' else candidate_dump
                    if not ready:
                        row['candidate_setup'] = built
                else:
                    # A compact executable fixture can be retained for codec
                    # tests without a copied upstream source tree.
                    row['dump_hex'] = raw.hex()
                encoded = json.dumps(row, ensure_ascii=False)
                if output:
                    output.write(encoded + '\n')
                    output.flush()
                print(json.dumps({key: row[key] for key in ('resp', 'type', 'wire', 'restore', 'equal', 'outbound_dump') if key in row}), flush=True)
    print(json.dumps(dict(value_encodings=types, inbound_differences=differences,
                          scope='DUMP/RESTORE values; no global RDB AUX')), flush=True)
    if not args.report_only:
        assert differences == 0


if __name__ == '__main__':
    main()
