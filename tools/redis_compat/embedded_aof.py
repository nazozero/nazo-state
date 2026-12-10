"""Compare the public embedded AOF API and its actual files with Redis 8.12.

Pass the compiled embedded_aof.rs client via --client. Both RESP versions use a
fresh Memory runtime. Redis reopens only the generated AOF directory, so neither
native durability nor a SAVE can conceal a missing or duplicated command.
"""
import argparse
from contextlib import closing
from io import BytesIO
import json
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

from persistence import redis_server
from topology import wait_for
from wire import Connection


def decode(raw):
    connection = object.__new__(Connection)
    connection.reader = BytesIO(bytes.fromhex(raw))
    value = connection.read()
    assert not connection.reader.read(1), 'multiple replies for one command'
    return value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--client', required=True)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    observations = differences = 0
    with args.output.open('w') as output:
        def compare(protocol, phase, command, expected, actual):
            nonlocal observations, differences
            observations += 1
            equal = expected == actual
            differences += not equal
            output.write(json.dumps(dict(protocol=protocol, phase=phase, command=command,
                                         expected=expected, actual=actual, equal=equal)) + '\n')
            output.flush()

        for protocol in (2, 3):
            with TemporaryDirectory() as temporary:
                root = Path(temporary)
                native, reference, restored = root / 'native', root / 'reference', root / 'restored'
                for directory in (native, reference, restored):
                    directory.mkdir()
                result = subprocess.run([args.client, str(native), str(protocol)],
                                        check=True, capture_output=True, text=True, timeout=30)
                rows = [json.loads(line) for line in result.stdout.splitlines()]
                with redis_server(args, reference, extra_args=('--enable-protected-configs', 'yes')) as port, \
                        closing(Connection(port, protocol)) as owner, closing(Connection(port, protocol)) as fresh:
                    for row in rows:
                        command = [bytes.fromhex(argument) for argument in row['request_hex']]
                        if command[:3] == [b'CONFIG', b'SET', b'dir']:
                            command[3] = str(reference).encode()
                        expected = (owner if row['actor'] == 'owner' else fresh).request(*command)
                        compare(protocol, 'commands/' + row['actor'],
                                [part.hex() for part in command], expected, decode(row['reply_hex']))
                shutil.copytree(native / 'appendonlydir', restored / 'appendonlydir')
                commands = [('GET', 'counter'), ('GET', 'hidden'), ('SELECT', 1), ('GET', 'other')]
                with redis_server(args, reference, True) as port, closing(Connection(port, protocol)) as oracle:
                    # Listening sockets can accept commands while AOF loading is active.
                    wait_for(lambda: oracle.request("PING") == ["+", "PONG"])
                    expected = [oracle.request(*command) for command in commands]
                with redis_server(args, restored, True) as port, closing(Connection(port, protocol)) as actual:
                    wait_for(lambda: actual.request("PING") == ["+", "PONG"])
                    for command, value in zip(commands, expected):
                        compare(protocol, 'Redis reads embedded AOF', command, value, actual.request(*command))
    print(json.dumps(dict(observations=observations, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
