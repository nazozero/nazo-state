#!/usr/bin/env python3
"""Fetch the fixed completed demand-reuse artifact once and fully inventory it.

The source-case must be frozen from actual API metadata before any network call.
This is independent audit infrastructure, not a producer or product executable.
Network authorization follows the earlier independent fetcher: no API token is
forwarded to artifact storage. No old 2-GiB / 20000-member extractor is imported.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import sys
import urllib.error
import urllib.parse
import urllib.request
import zipfile

REPOSITORY = 'nazozero/nazo-state'
SOURCE_RUN = 48854468538
SOURCE_HEAD = '2738c1de0b52c206a9b7ccc928464f9f62fbaa47'
SOURCE_BRANCH = 'research/pr158-session-d-demand-reuse-20261211'
ARTIFACT_NAME = 'exact-native-lua-demand-reuse-lifecycle'
MAX_EXPANDED = 12 * 1024**3
MAX_MEMBERS = 100000
FREE_MARGIN = 1024**3
MAX_METADATA = 1024**2
CHUNK = 1024**2
IDENTITY_FIELDS = ('repository', 'run_id', 'head_sha', 'head_branch', 'artifact_id',
    'artifact_name', 'archive_bytes', 'archive_sha256', 'source_conclusion', 'run_attempt')
LIMITS = {'maximum_expanded_bytes': MAX_EXPANDED, 'maximum_members': MAX_MEMBERS,
    'minimum_free_after_extract_bytes': FREE_MARGIN}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def file_identity(path):
    digest = hashlib.sha256(); length = 0
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(CHUNK), b''):
            digest.update(block); length += len(block)
    return {'bytes': length, 'sha256': digest.hexdigest()}


def validate_case(case):
    require(isinstance(case, dict) and case.get('schema') == 'pr158.demand-reuse-audit-source-case.v1'
        and case.get('frozen') is True, 'source-case is not explicitly frozen; no network is permitted')
    fixed = {'repository': REPOSITORY, 'run_id': SOURCE_RUN, 'head_sha': SOURCE_HEAD,
        'head_branch': SOURCE_BRANCH, 'artifact_name': ARTIFACT_NAME}
    for name, value in fixed.items():
        require(type(case.get(name)) is type(value) and case[name] == value, 'source-case fixed identity differs: ' + name)
    for name in ('artifact_id', 'archive_bytes', 'run_attempt'):
        require(type(case.get(name)) is int and case[name] > 0, 'source-case still lacks actual ' + name)
    require(isinstance(case.get('archive_sha256'), str)
        and re.fullmatch(r'[0-9a-f]{64}', case['archive_sha256']) is not None
        and case['archive_sha256'] != '0' * 64, 'source-case lacks actual complete ZIP SHA256')
    require(case.get('source_conclusion') in ('success', 'failure', 'cancelled', 'timed_out',
        'neutral', 'skipped', 'action_required', 'stale', 'startup_failure'),
        'source-case lacks a completed actual conclusion')
    require(case.get('download_limits') == LIMITS, 'frozen extraction limits differ')
    return case


def load_case(path):
    with Path(path).open('rb') as stream:
        raw = stream.read(MAX_METADATA + 1)
    require(len(raw) <= MAX_METADATA, 'source-case exceeds bounded JSON size')
    return validate_case(json.loads(raw))


def validate_metadata(case, run, artifact):
    require(run.get('id') == case['run_id'] and run.get('head_sha') == case['head_sha']
        and run.get('head_branch') == case['head_branch'] and run.get('status') == 'completed'
        and run.get('conclusion') == case['source_conclusion'] and run.get('run_attempt') == case['run_attempt']
        and run.get('repository', {}).get('full_name') == REPOSITORY,
        'actual source workflow run differs from the pre-frozen completed run')
    require(artifact.get('id') == case['artifact_id'] and artifact.get('name') == case['artifact_name']
        and artifact.get('size_in_bytes') == case['archive_bytes'] and artifact.get('expired') is False
        and artifact.get('digest') == 'sha256:' + case['archive_sha256']
        and artifact.get('workflow_run', {}).get('id') == case['run_id']
        and artifact.get('workflow_run', {}).get('head_sha') == case['head_sha'],
        'actual artifact differs from the pre-frozen original ZIP')


def safe_member(item):
    raw = item.filename
    require(getattr(item, 'orig_filename', raw) == raw and '\x00' not in raw, 'NUL or truncated member name')
    name = raw[:-1] if item.is_dir() else raw
    path = PurePosixPath(name)
    require(bool(name) and str(path) == name and name != '.' and not path.is_absolute()
        and '..' not in path.parts and '\\' not in name and ':' not in path.parts[0],
        'noncanonical or escaping ZIP member')
    require(not item.flag_bits & 1, 'encrypted ZIP members are forbidden')
    mode = stat.S_IFMT(item.external_attr >> 16)
    require(mode in (0, stat.S_IFREG, stat.S_IFDIR), 'nonregular ZIP member')
    require(not (mode == stat.S_IFDIR and not item.is_dir()), 'directory mode with regular-file name')
    require(type(item.file_size) is int and item.file_size >= 0
        and (not item.is_dir() or item.file_size == 0), 'invalid declared member size')
    return name


def inspect_members(source):
    members = source.infolist()
    require(0 < len(members) <= MAX_MEMBERS, 'ZIP exceeds 100000-member bound or is empty')
    seen, files, directories = set(), set(), set()
    expanded = 0
    for item in members:
        name = safe_member(item)
        require(name not in seen, 'duplicate canonical ZIP member')
        seen.add(name)
        if item.is_dir():
            directories.add(name)
        else:
            files.add(name); expanded += item.file_size
            require(expanded <= MAX_EXPANDED, 'ZIP exceeds 12-GiB expanded bound')
    for name in seen:
        require(not any(str(parent) in files for parent in PurePosixPath(name).parents if str(parent) != '.'),
            'ZIP regular file is also a parent directory')
    return members, {'archive_members': len(members), 'archive_regular_members': len(files),
        'archive_directory_members': len(directories), 'expanded_bytes': expanded}


def extract_and_inventory(archive, destination, index_path):
    """Preflight every path and capacity, then stream every regular file to disk."""
    destination, index_path = Path(destination).resolve(), Path(index_path).resolve()
    require(not destination.exists() and not index_path.exists(), 'existing extracted evidence cannot be overwritten')
    with zipfile.ZipFile(archive) as source:
        members, summary = inspect_members(source)
        disk = shutil.disk_usage(destination.parent)
        require(disk.free >= summary['expanded_bytes'] + FREE_MARGIN,
            'insufficient free space for complete extraction plus 1 GiB reserve')
        destination.mkdir(parents=True, exist_ok=False)
        actual_total = actual_files = 0
        with index_path.open('x') as index:
            for item in members:
                name = safe_member(item)
                output = destination / name
                require(output.resolve().is_relative_to(destination), 'member escaped the new extraction root')
                if item.is_dir():
                    output.mkdir(parents=True, exist_ok=True)
                    continue
                output.parent.mkdir(parents=True, exist_ok=True)
                digest = hashlib.sha256(); length = 0
                with source.open(item) as stream, output.open('xb') as retained:
                    for block in iter(lambda: stream.read(CHUNK), b''):
                        length += len(block)
                        require(length <= item.file_size, 'actual member exceeds its declared expanded size')
                        digest.update(block); retained.write(block)
                require(length == item.file_size, 'actual extracted member was truncated')
                actual_total += length; actual_files += 1
                index.write(json.dumps({'path': name, 'bytes': length, 'sha256': digest.hexdigest()},
                    sort_keys=True, separators=(',', ':')) + '\n')
                index.flush()
        require(actual_total == summary['expanded_bytes'] and actual_files == summary['archive_regular_members'],
            'complete member inventory disagrees with extracted bytes')
    return {**summary, 'extraction_disk': {'total_bytes': disk.total, 'used_bytes': disk.used, 'free_bytes': disk.free},
        'extraction_limits': LIMITS, 'member_index': {'path': index_path.name, **file_identity(index_path)},
        'member_index_complete': True, 'unpacked_path': str(destination),
        'all_regular_members_sha256': True}


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, fp, code, message, headers, new_url):
        return None


def storage_request(location):
    parsed = urllib.parse.urlparse(location)
    require(parsed.scheme == 'https' and parsed.hostname and not parsed.username and not parsed.password,
        'artifact redirect is not a credential-free HTTPS storage address')
    # This new request has no Authorization header from the GitHub API request.
    return urllib.request.Request(location, headers={'User-Agent': 'pr158-demand-reuse-independent-audit'})


def copy_archive(response, destination, case):
    digest = hashlib.sha256(); length = 0
    with Path(destination).open('xb') as stream:
        for block in iter(lambda: response.read(CHUNK), b''):
            length += len(block)
            require(length <= case['archive_bytes'], 'download exceeds the pre-frozen archive length')
            digest.update(block); stream.write(block)
    actual = {'archive_bytes': length, 'archive_sha256': digest.hexdigest()}
    require(all(actual[key] == case[key] for key in actual), 'downloaded ZIP byte count or SHA256 differs')
    return actual


def fetch(source_case, out):
    out = Path(out).resolve(); out.mkdir(parents=True, exist_ok=False)
    record = {'schema': 'pr158.independent-evidence-download.v1', 'status': 'incomplete',
        'started_utc': datetime.now(timezone.utc).isoformat(), 'no_retry': True,
        'fetcher_sha256': file_identity(__file__)['sha256'],
        'member_index_complete': False, 'archive_download_attempts': 0,
        'audit_run': {key: os.environ.get(key) for key in
            ('GITHUB_RUN_ID', 'GITHUB_RUN_ATTEMPT', 'GITHUB_SHA', 'RUNNER_OS', 'RUNNER_ARCH')}}
    try:
        # Validate the independent frozen case before acquiring a token or creating
        # any network opener. Preserve the exact input bytes, not a reserialization.
        case = load_case(source_case)
        copied_case = out / 'source-case.json'
        shutil.copyfile(source_case, copied_case)
        record.update({name: case[name] for name in IDENTITY_FIELDS})
        record['source_case'] = {'path': copied_case.name, **file_identity(copied_case)}
        opener = urllib.request.build_opener(NoRedirect())
        token = os.environ['GH_TOKEN']

        def request(path):
            return urllib.request.Request('https://api.github.com/repos/' + REPOSITORY + path,
                headers={'Authorization': 'Bearer ' + token, 'Accept': 'application/vnd.github+json',
                    'X-GitHub-Api-Version': '2022-11-28', 'User-Agent': 'pr158-demand-reuse-independent-audit'})

        def metadata(path, filename):
            with opener.open(request(path), timeout=60) as response:
                raw = response.read(MAX_METADATA + 1)
            require(len(raw) <= MAX_METADATA, 'GitHub metadata exceeds bounded response size')
            (out / filename).write_bytes(raw)
            record[filename + '_sha256'] = hashlib.sha256(raw).hexdigest()
            return json.loads(raw)

        run = metadata('/actions/runs/' + str(case['run_id']), 'source-run.json')
        artifact = metadata('/actions/artifacts/' + str(case['artifact_id']), 'source-artifact.json')
        validate_metadata(case, run, artifact)
        require(shutil.disk_usage(out).free >= case['archive_bytes'] + FREE_MARGIN,
            'insufficient free space for frozen archive download plus 1 GiB reserve')
        record['archive_download_attempts'] = 1
        try:
            response = opener.open(request('/actions/artifacts/' + str(case['artifact_id']) + '/zip'), timeout=60)
        except urllib.error.HTTPError as redirect:
            if redirect.code != 302:
                raise
            location = redirect.headers.get('Location', '')
            redirect.close()
            response = urllib.request.urlopen(storage_request(location), timeout=60)
        archive = out / 'source.zip'
        with response:
            record.update(copy_archive(response, archive, case))
        record['archive_path'] = str(archive)
        record['archive_whole_sha256_verified'] = True
        record.update(extract_and_inventory(archive, out / 'unpacked', out / 'archive-members.jsonl'))
        record['status'] = 'verified'
    except Exception as error:
        # urllib exceptions may contain signed URLs; do not retain those strings.
        record['error'] = {'type': type(error).__name__, 'http_code': getattr(error, 'code', None),
            'message': str(error) if isinstance(error, ValueError)
                else 'download/extraction failed; available original metadata and partial files retained'}
        index = out / 'archive-members.jsonl'
        if index.exists():
            record['partial_member_index'] = {'path': index.name, **file_identity(index)}
    finally:
        record['finished_utc'] = datetime.now(timezone.utc).isoformat()
        (out / 'provenance.json').write_text(json.dumps(record, sort_keys=True, indent=2) + '\n')
    print(json.dumps({key: record.get(key) for key in
        ('status', 'run_id', 'artifact_id', 'archive_bytes', 'archive_sha256',
         'archive_members', 'expanded_bytes', 'member_index_complete', 'error')}))
    return 0 if record['status'] == 'verified' else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source-case', type=Path, required=True)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--check-case', action='store_true')
    args = parser.parse_args()
    if args.check_case:
        case = load_case(args.source_case)
        print(json.dumps({'source_case': 'frozen', 'run_id': case['run_id'], 'artifact_id': case['artifact_id']}))
        return 0
    require(args.output is not None, '--output is required for a download')
    return fetch(args.source_case, args.output)


if __name__ == '__main__':
    sys.exit(main())
