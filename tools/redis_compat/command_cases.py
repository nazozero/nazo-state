"""Check the shared data-command scenarios on a fresh service for each wire version."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from persistence import plain
from servers import server
from wire import Connection, successful_reply


def check(client, case):
    if not case["commands"]:
        raise ValueError(f"empty scenario: {case['name']}")
    for request in case["commands"]:
        reply = client.request(*(bytes(arg) if isinstance(arg, list) else arg for arg in request))
        if not successful_reply(reply):
            raise ValueError((case["name"], request, reply))
    if plain(reply) != case["expect"]:
        raise ValueError((case["name"], case["expect"], reply))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nazo-server", required=True, type=Path)
    args = parser.parse_args()
    cases = json.loads((Path(__file__).resolve().parents[1] / "command_cases.json").read_bytes())
    required = {request[0].lower() for case in cases for request in case["commands"]}
    for version in (2, 3):
        with (
            TemporaryDirectory() as tmp,
            server(args.nazo_server.resolve(), Path(tmp)) as port,
            closing(Connection(port, version)) as client,
        ):
            advertised = {name.lower() for name in plain(client.request("COMMAND", "LIST"))}
            if missing := required - advertised:
                raise ValueError(f"RESP{version} COMMAND LIST omitted {sorted(missing)}")
            for case in cases:
                check(client, case)
                print(json.dumps(dict(protocol=version, case=case["name"], checks=len(case["commands"]))))


if __name__ == "__main__":
    main()
