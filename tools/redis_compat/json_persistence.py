"""Redis JSON typed-array persistence and post-load arithmetic observations."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path

from servers import reference
from wire import Connection


def cases():
    payloads = (
        ('ordinary', '[0.3,0.1,0.7,1.0,2.5,100.0]'),
        ('precision', '[0.3333333333333333,1.0001,-0.00000001,65504.0]'),
        ('mixed', '{"array":[0.1,0.3,1.0],"integer":[1,2,3],"nested":[[0.1,0.2]]}'),
    )
    for hint in ('default', 'FP64', 'FP32', 'FP16', 'BF16'):
        for label, payload in payloads:
            options = [] if hint == 'default' else ['FPHA', hint]
            yield hint + '/' + label, ('JSON.SET', 'json:persist', '$', payload, *options)


def observe(connection):
    queries = [
        ('JSON.GET', 'json:persist'),
        ('JSON.GET', 'json:persist', '$'),
        ('JSON.GET', 'json:persist', '$[0]', '$[1]'),
        ('JSON.GET', 'json:persist', '$[*]'),
        ('JSON.GET', 'json:persist', '$.array[0]'),
        ('JSON.RESP', 'json:persist', '$'),
    ]
    return [[list(query), connection.request(*query)] for query in queries]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    with ExitStack() as stack:
        port = stack.enter_context(reference(args, 'distribution'))
        output = stack.enter_context(args.output.open('w'))
        client = stack.enter_context(closing(Connection(port, 2)))
        for name, setup in cases():
            client.request('DEL', 'json:persist')
            reply = client.request(*setup)
            row = dict(case=name, setup=reply, command=setup)
            if reply == ['+', 'OK']:
                raw = bytes.fromhex(client.request('DUMP', 'json:persist')[1])
                row['dump_hex'] = raw.hex()
                row['before'] = observe(client)
                client.request('DEL', 'json:persist')
                row['restore'] = client.request('RESTORE', 'json:persist', 0, raw)
                row['after'] = observe(client)
                # Multi-path JSON.GET object-member order varies between calls.
                # Preserve it in the raw evidence instead of treating it as a
                # mutation of the document or sorting array elements.
                row['roundtrip_same_wire'] = row['before'] == row['after']
                mutations = [
                    ('JSON.NUMINCRBY', 'json:persist', '$[0]', '0.0001'),
                    ('JSON.GET', 'json:persist', '$'),
                    ('JSON.GET', 'json:persist', '$[0]'),
                    ('JSON.SET', 'json:persist', '$[1]', '0.123456789'),
                    ('JSON.GET', 'json:persist', '$'),
                    ('JSON.ARRAPPEND', 'json:persist', '$', '1e10'),
                    ('JSON.GET', 'json:persist', '$'),
                    ('JSON.NUMINCRBY', 'json:persist', '$.array[0]', '0.0001'),
                    ('JSON.GET', 'json:persist', '$.array'),
                ]
                row['mutations'] = [[list(command), client.request(*command)] for command in mutations]
            output.write(json.dumps(row, ensure_ascii=False) + '\n')
            output.flush()
        for hint in ('FP16', 'BF16', 'FP32'):
            name = hint + '/range'
            reply = client.request('JSON.SET', 'json:range', '$', '[0.1,1e100]', 'FPHA', hint)
            output.write(json.dumps(dict(case=name, setup=reply)) + '\n')
        transitions = [
            ('JSON.NUMINCRBY', 'json:persist', '$[0]', '0.0001'),
            ('JSON.NUMINCRBY', 'json:persist', '$[0]', '70000.0'),
            ('JSON.NUMINCRBY', 'json:persist', '$[0]', '0.0'),
            ('JSON.NUMINCRBY', 'json:persist', '$[0]', '300'),
            ('JSON.NUMMULTBY', 'json:persist', '$[0]', '1e10'),
            ('JSON.SET', 'json:persist', '$[0]', '2.5'),
            ('JSON.SET', 'json:persist', '$[0]', '2'),
            ('JSON.ARRAPPEND', 'json:persist', '$', '2.5'),
            ('JSON.ARRAPPEND', 'json:persist', '$', '0.3'),
            ('JSON.ARRAPPEND', 'json:persist', '$', '2'),
            ('JSON.ARRPOP', 'json:persist', '$', '0'),
            ('JSON.CLEAR', 'json:persist', '$[0]'),
            ('JSON.CLEAR', 'json:persist', '$'),
            ('JSON.MERGE', 'json:persist', '$[0]', '5'),
            ('JSON.DEL', 'json:persist', '$[0]'),
        ]
        for hint, payload in [('default', '[1.5,2.5]'), ('default', '[1,2]'),
                              ('default', '[1.5]'), ('FP16', '[0.3,0.1]'),
                              ('FP32', '[0.3,0.1]'), ('BF16', '[0.3,0.1]')]:
            options = [] if hint == 'default' else ['FPHA', hint]
            for command in transitions:
                client.request('JSON.SET', 'json:persist', '$', payload, *options)
                before = client.request('DUMP', 'json:persist')
                reply = client.request(*command)
                row = dict(case=f'{hint}/{payload}/{command[0]}/{command[2:]}',
                    command=command, reply=reply, before_dump=before,
                    after_dump=client.request('DUMP', 'json:persist'), after=observe(client))
                output.write(json.dumps(row) + '\n')
    print(json.dumps(dict(observations=108, source='Redis 8.12 typed JSON persistence')), flush=True)


if __name__ == '__main__':
    main()
