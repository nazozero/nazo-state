#!/usr/bin/env python3
"""Download the frozen failed demand artifact once, without extracting its bodies.

The old run remains failed. Network logic derives from the frozen independent
evidence fetcher; the API token is never forwarded to the storage host.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import urllib.error
import urllib.parse
import urllib.request

REPOSITORY = 'nazozero/nazo-state'
ORIGIN = {
    'run_id': 48839008374, 'artifact_id': 16555642139,
    'artifact_name': 'native-lua-demand-full-lifecycle',
    'head_sha': '7e98d1d499cf23cafb4a4dce5ac444403b744f27',
    'head_branch': 'research/pr158-session-d-demand-study-20261211',
    'archive_bytes': 545493354,
    'archive_sha256': '97b70c83dc6267452716157bbf935b303e826b9f10c95d99dbb2953f2929c365',
    'source_conclusion': 'failure',
}


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, fp, code, message, headers, new_url):
        return None


def validate_metadata(case, run, artifact):
    if not (run.get('id') == case['run_id'] and run.get('head_sha') == case['head_sha']
            and run.get('head_branch') == case['head_branch'] and run.get('status') == 'completed'
            and run.get('conclusion') == case['source_conclusion'] and run.get('repository', {}).get('full_name') == REPOSITORY):
        raise ValueError('the actual source workflow run differs from the frozen failed demand run')
    if not (artifact.get('id') == case['artifact_id'] and artifact.get('name') == case['artifact_name']
            and artifact.get('size_in_bytes') == case['archive_bytes'] and artifact.get('expired') is False
            and artifact.get('digest') == 'sha256:' + case['archive_sha256']
            and artifact.get('workflow_run', {}).get('id') == case['run_id']
            and artifact.get('workflow_run', {}).get('head_sha') == case['head_sha']):
        raise ValueError('the actual artifact identity differs from the frozen original ZIP')


def archive_identity(path, case):
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(block)
    actual = {'archive_bytes': path.stat().st_size, 'archive_sha256': digest.hexdigest()}
    if any(actual[k] != case[k] for k in actual):
        raise ValueError('the downloaded ZIP byte count or SHA-256 differs')
    return actual


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    case = ORIGIN
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    record = {'schema': 'pr158.lua-demand-origin-download.v1', 'status': 'incomplete',
        'repository': REPOSITORY, **case, 'started_utc': datetime.now(timezone.utc).isoformat(),
        'fetcher_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        'audit_run': {k: os.environ.get(k) for k in ['GITHUB_RUN_ID', 'GITHUB_RUN_ATTEMPT', 'GITHUB_SHA', 'RUNNER_OS', 'RUNNER_ARCH']}}
    opener = urllib.request.build_opener(NoRedirect())
    token = os.environ['GH_TOKEN']

    def request(path):
        return urllib.request.Request('https://api.github.com/repos/' + REPOSITORY + path,
            headers={'Authorization': 'Bearer ' + token, 'Accept': 'application/vnd.github+json',
                'X-GitHub-Api-Version': '2022-11-28', 'User-Agent': 'pr158-independent-evidence-audit'})

    def metadata(path, filename):
        with opener.open(request(path), timeout=60) as response:
            raw = response.read(1024 * 1024 + 1)
        if len(raw) > 1024 * 1024:
            raise ValueError('the GitHub metadata response exceeds its bounded input size')
        (out / filename).write_bytes(raw)
        record[filename + '_sha256'] = hashlib.sha256(raw).hexdigest()
        return json.loads(raw)

    try:
        run = metadata('/actions/runs/' + str(case['run_id']), 'source-run.json')
        artifact = metadata('/actions/artifacts/' + str(case['artifact_id']), 'source-artifact.json')
        validate_metadata(case, run, artifact)
        try:
            response = opener.open(request('/actions/artifacts/' + str(case['artifact_id']) + '/zip'), timeout=60)
        except urllib.error.HTTPError as redirect:
            if redirect.code != 302:
                raise
            location = redirect.headers.get('Location', '')
            redirect.close()
            parsed = urllib.parse.urlparse(location)
            if parsed.scheme != 'https' or not parsed.hostname or parsed.username or parsed.password:
                raise ValueError('the artifact redirect is not an HTTPS storage address')
            # A fresh unauthenticated request; the API token never reaches the storage host.
            response = urllib.request.urlopen(urllib.request.Request(location,
                headers={'User-Agent': 'pr158-independent-evidence-audit'}), timeout=60)
        archive = out / 'source.zip'
        with response, archive.open('xb') as stream:
            written = 0
            while block := response.read(1024 * 1024):
                written += len(block)
                if written > case['archive_bytes']:
                    raise ValueError('download exceeded the frozen archive byte count')
                stream.write(block)
        record.update(archive_identity(archive, case))
        record.update(archive_path=str(archive), extraction_performed=False, no_retry=True)
        record['status'] = 'verified'
    except Exception as error:
        # Network exception strings can contain a signed redirect URL. Never log them.
        record['error'] = {'type': type(error).__name__, 'http_code': getattr(error, 'code', None),
            'message': str(error) if isinstance(error, ValueError) else 'fetch failed; original metadata and partial bytes were retained'}
    finally:
        record['finished_utc'] = datetime.now(timezone.utc).isoformat()
        (out / 'provenance.json').write_text(json.dumps(record, indent=2, sort_keys=True) + '\n')
    print(json.dumps({k: record.get(k) for k in ['status', 'run_id', 'artifact_id', 'archive_bytes', 'archive_sha256', 'error']}))
    return 0 if record['status'] == 'verified' else 1


if __name__ == '__main__':
    raise SystemExit(main())
