#!/usr/bin/env python3
"""Split a fixed existing artifact without executing or altering its contents."""
import hashlib
import json
import os
from pathlib import Path
import urllib.error
import urllib.parse
import urllib.request

ARTIFACT = 16552380400
SIZE = 580849812
DIGEST = 'd7340eaf4c04524a77573085211d4146528dc8c8abe9cec0f85fdc7d6931df69'
PART_BYTES = 128 * 1024 * 1024
API = 'https://api.github.com/repos/nazozero/nazo-state/actions/artifacts/' + str(ARTIFACT)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def main():
    out = Path('transport')
    out.mkdir(exist_ok=False)
    headers = {'Authorization': 'Bearer ' + os.environ['GITHUB_TOKEN'],
               'Accept': 'application/vnd.github+json',
               'X-GitHub-Api-Version': '2022-11-28'}
    opener = urllib.request.build_opener(NoRedirect)
    with opener.open(urllib.request.Request(API, headers=headers), timeout=60) as response:
        original = json.load(response)
    assert original['id'] == ARTIFACT and original['size_in_bytes'] == SIZE
    assert original['digest'] == 'sha256:' + DIGEST and not original['expired']
    assert original['workflow_run']['id'] == 48827667082
    try:
        opener.open(urllib.request.Request(API + '/zip', headers=headers), timeout=60)
        raise RuntimeError('expected the documented artifact redirect')
    except urllib.error.HTTPError as error:
        if error.code != 302:
            raise RuntimeError('artifact redirect returned status ' + str(error.code)) from None
        location = error.headers['Location']
    assert urllib.parse.urlsplit(location).scheme == 'https'
    # The signed download receives no GitHub credential. Never log its URL.
    total = 0
    whole = hashlib.sha256()
    parts = []
    with urllib.request.urlopen(urllib.request.Request(location), timeout=60) as source:
        for number in range((SIZE + PART_BYTES - 1) // PART_BYTES):
            directory = out / ('part-' + str(number))
            directory.mkdir()
            path = directory / 'original.zip.part'
            remaining = min(PART_BYTES, SIZE - total)
            part = hashlib.sha256()
            count = 0
            with path.open('xb') as sink:
                while remaining:
                    data = source.read(min(1024 * 1024, remaining))
                    if not data:
                        raise RuntimeError('truncated artifact')
                    sink.write(data)
                    part.update(data)
                    whole.update(data)
                    count += len(data)
                    total += len(data)
                    remaining -= len(data)
            parts.append({'number': number, 'bytes': count, 'sha256': part.hexdigest()})
        assert not source.read(1), 'artifact exceeds its exact declared size'
    assert total == SIZE and whole.hexdigest() == DIGEST
    manifest = {'schema': 'pr158-existing-api-artifact-transport-r1', 'complete': True,
                'original_artifact': original, 'original_bytes': total,
                'original_sha256': whole.hexdigest(), 'part_bytes': PART_BYTES,
                'parts': parts, 'product_executed': False,
                'scope': 'Byte-exact transport of one existing artifact. No rebuild, measurement, filtering, or acceptance.'}
    encoded = json.dumps(manifest, indent=2, sort_keys=True) + '\n'
    for row in parts:
        (out / ('part-' + str(row['number'])) / 'transport.json').write_text(encoded)
    print(json.dumps({'complete': True, 'parts': len(parts), 'bytes': total, 'sha256': whole.hexdigest()}))


if __name__ == '__main__':
    main()
