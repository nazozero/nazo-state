"""Compare BACKUP's temporary AOF runtime with configured durability and ACKs.

The 48 stable state observations cover RESP2/3, configured AOF on/off, promotion
during an off backup, and both SEAL and ABORT. Polling only waits for the documented
incrementing state. Actual journal sizes are retained as diagnostics; their field
presence is compared, while different valid RDB/AOF encodings need not have the
same byte size.
"""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from persistence import backup_info, persistence_info, redis_server
from streams import server
from wire import Connection


def probe(args, protocol, initially_on, promote, ending, candidate):
    with TemporaryDirectory() as temporary:
        directory = Path(temporary)
        process = server(args.candidate, directory, extra_args=(
            '--appendonly', 'yes' if initially_on else 'no', '--appendfsync', 'always'
        )) if candidate else redis_server(args, directory, initially_on)
        with process as port, closing(Connection(port, protocol)) as connection:
            assert connection.request('SET', 'counter', 0) == ['+', 'OK']

            def observe(phase):
                fields, backup = persistence_info(connection), backup_info(connection)
                return dict(phase=phase,
                    config=connection.request('CONFIG', 'GET', 'appendonly'),
                    aof_enabled=fields['aof_enabled'],
                    aof_size_present='aof_current_size' in fields,
                    aof_current_size=fields.get('aof_current_size'),
                    backup_state=backup['state'], backup_error=backup['error'],
                    waitaof=connection.request('WAITAOF', 1, 0, 1))

            rows = [observe('before')]
            assert connection.request('BACKUP', 'START') == ['+', 'OK']
            until = time.monotonic() + 10
            while backup_info(connection)['state'] != 'incrementing':
                if time.monotonic() >= until:
                    raise TimeoutError(('backup did not become ready', backup_info(connection)))
                time.sleep(.01)
            rows.append(observe('incrementing'))
            assert connection.request('INCR', 'counter') == [':', '1']
            assert connection.request('CONFIG', 'SET', 'appendonly',
                                      'yes' if promote or initially_on else 'no') == ['+', 'OK']
            rows.append(observe('after config and write'))
            assert connection.request('BACKUP', ending) == ['+', 'OK']
            rows.append(observe(ending.lower()))
            return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    observations = differences = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            for initially_on, promote in ((False, False), (False, True), (True, False)):
                for ending in ('SEAL', 'ABORT'):
                    reference = probe(args, protocol, initially_on, promote, ending, False)
                    actual = probe(args, protocol, initially_on, promote, ending, bool(args.candidate))
                    for expected, observed in zip(reference, actual, strict=True):
                        visible = lambda row: {key: value for key, value in row.items()
                                               if key != 'aof_current_size'}
                        equal = visible(expected) == visible(observed)
                        observations += 1
                        differences += not equal
                        output.write(json.dumps(dict(protocol=protocol, initially_on=initially_on,
                            promote=promote, ending=ending, reference=expected,
                            candidate=observed, equal=equal)) + '\n')
                        output.flush()
    print(json.dumps(dict(observations=observations, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
