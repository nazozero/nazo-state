"""Count fixture branches through a labelled fake transport; no semantic claim."""
from contextlib import contextmanager
import hashlib
import importlib.util
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent


def validate(output):
    output = Path(output)
    output.mkdir(parents=True, exist_ok=False)
    sys.path.insert(0, str(HERE/'correctness'))
    spec = importlib.util.spec_from_file_location('labelled_resp3_fixture_schema', HERE/'correctness/resp3_request_cases.py')
    oracle = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(oracle)

    class Report:
        def __init__(self):
            self.data = dict(commands=0, exchanges=0, durable_reopens=0)
            self.cases = []

        @contextmanager
        def case(self, name, expectation='positive'):
            self.cases.append(dict(name=name, expectation=expectation))
            yield

    class FakeServer:
        def __init__(self, binary, mode, root, report, store=None):
            self.root, self.store = root, store or root/'store'
        def start(self): pass
        def close(self): pass
        def kill_after_ack(self): pass

    class FakeWire:
        def __init__(self, server, report, name='primary'):
            self.report = report
        def hello(self, protocol):
            self.report.data['commands'] += 1
            self.report.data['exchanges'] += 1
        def exchange(self, label, request, wanted, command_count=1):
            self.report.data['commands'] += command_count
            self.report.data['exchanges'] += 1
        def fragment_exchange(self, *args): self.exchange(*args)
        def require_eof(self, label): pass
        def finish(self): self.exchange('fake QUIT', b'', b'')
        def close(self): pass

    original = oracle.OwnedServer, oracle.ExtendedWire
    try:
        oracle.OwnedServer, oracle.ExtendedWire = FakeServer, FakeWire
        report = Report()
        for mode in oracle.MODES:
            for protocol in oracle.PROTOCOLS:
                oracle.cell(Path('/schema-not-executable'), mode, protocol, output/f'{mode}-resp{protocol}', report)
    finally:
        oracle.OwnedServer, oracle.ExtendedWire = original
    result = dict(schema='labelled-fixture-branch-count-only', complete=True,
                  product_or_socket_executed=False, compiler_executed=False,
                  patched_classes_in_memory_only=True, **report.data, cases=report.cases,
                  case_count=len(report.cases),
                  positive=sum(row['expectation'] == 'positive' for row in report.cases),
                  negative_protocol=sum(row['expectation'] == 'negative_protocol' for row in report.cases),
                  fixture_sha256=hashlib.sha256((HERE/'correctness/resp3_request_cases.py').read_bytes()).hexdigest())
    assert (result['case_count'], result['positive'], result['negative_protocol'], result['commands'], result['exchanges'], result['durable_reopens']) == (72, 60, 12, 386, 204, 4)
    (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
    return result
