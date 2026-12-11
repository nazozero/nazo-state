#!/usr/bin/env python3
"""Fetch one frozen Actions evidence ZIP; never forward an API token to storage."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import stat
import urllib.error
import urllib.parse
import urllib.request
import zipfile

REPOSITORY = 'nazozero/nazo-state'
CASES = {
    'on-demand': {
        'run_id': 48827854234, 'artifact_id': 16548156600,
        'artifact_name': 'on-demand-resource-correctness-48827854234-1',
        'head_sha': 'c75287c813c0bd89055128c993192cf76de910c5',
        'head_branch': 'research/pr158-session-d-on-demand-candidate-20261211',
        'archive_bytes': 121956212,
        'archive_sha256': 'bf18f0e8935b0bfa19b1223f16fc963e04b2e1848bbccfea9c5464bf914c2515',
    },
    'completion': {
        'run_id': 48813408572, 'artifact_id': 16546492237,
        'artifact_name': 'completion-count-full-feature-lifecycle',
        'head_sha': '9a43a86c39b691f3a05aa5b045ea42990ca7da20',
        'head_branch': 'research/pr158-session-d-completion-study-20261211',
        'archive_bytes': 145248349,
        'archive_sha256': 'c787f2c6f8242def7c989f707ffb0065a8bcb6cc46b0a98612cc95a8d285c59c',
    },
}


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, fp, code, message, headers, new_url):
        return None


def validate_metadata(case, run, artifact):
    if not (run.get('id') == case['run_id'] and run.get('head_sha') == case['head_sha']
            and run.get('head_branch') == case['head_branch'] and run.get('status') == 'completed'
            and run.get('conclusion') == 'success' and run.get('repository', {}).get('full_name') == REPOSITORY):
        raise ValueError('the actual source workflow run differs from the frozen successful run')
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


def extract_evidence(archive, destination):
    with zipfile.ZipFile(archive) as source:
        members = source.infolist()
        total = sum(member.file_size for member in members)
        if total > 2 * 1024**3 or len(members) > 20000:
            raise ValueError('the frozen evidence archive exceeds the declared audit bound')
        seen = set()
        for member in members:
            path = PurePosixPath(member.filename)
            if (path.is_absolute() or '..' in path.parts or '\\' in member.filename
                    or member.filename in seen or stat.S_ISLNK(member.external_attr >> 16)):
                raise ValueError('the evidence archive contains a nonregular or escaping member')
            seen.add(member.filename)
            if not (destination / member.filename).resolve().is_relative_to(destination.resolve()):
                raise ValueError('the evidence archive member escaped the destination')
        if shutil.disk_usage(destination.parent).free < total + 64 * 1024**2:
            raise ValueError('insufficient free disk to retain the original evidence bytes')
        destination.mkdir(parents=True, exist_ok=False)
        source.extractall(destination)
    return {'archive_members': len(members), 'expanded_bytes': total}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--case', choices=sorted(CASES), required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    case = CASES[args.case]
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    record = {'schema': 'pr158.independent-evidence-download.v1', 'status': 'incomplete',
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
        with response, archive.open('wb') as stream:
            shutil.copyfileobj(response, stream, length=1024 * 1024)
        record.update(archive_identity(archive, case))
        record.update(extract_evidence(archive, out / 'unpacked'))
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
