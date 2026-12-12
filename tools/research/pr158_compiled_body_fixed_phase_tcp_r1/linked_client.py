"""Read-only import of the already successful std-client link artifact."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import urllib.error
import urllib.parse
import urllib.request
import zipfile

from artifact_import import identity, read, require, sha, save

HERE = Path(__file__).resolve().parent


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, fp, code, message, headers, newurl):
        return None


def import_linked_client(private):
    pin = read(HERE / 'linked-client-input.json')
    output = private / 'linked-client'
    output.mkdir(parents=True, exist_ok=False)
    token = os.environ.get('GITHUB_TOKEN')
    require(token, 'read-only Actions token is missing')
    opener = urllib.request.build_opener(NoRedirect)
    endpoint = 'https://api.github.com/repos/nazozero/nazo-state/actions/artifacts/' + str(pin['artifact_id'])
    headers = {'Authorization': 'Bearer ' + token, 'Accept': 'application/vnd.github+json',
               'X-GitHub-Api-Version': '2022-11-28', 'User-Agent': 'pr158-fixed-phase-readonly-import'}
    with opener.open(urllib.request.Request(endpoint, headers=headers), timeout=60) as response:
        metadata = json.load(response)
    require(metadata['id'] == pin['artifact_id'] and metadata['name'] == pin['artifact_name']
            and metadata['size_in_bytes'] == pin['zip_bytes'] and metadata['expired'] is False
            and metadata['workflow_run']['id'] == pin['run_id']
            and metadata['workflow_run']['head_sha'] == pin['helper_head'],
            'std-client artifact ID/run/head/name/size differs')
    save(output / 'artifact-metadata.json', metadata)
    try:
        with opener.open(urllib.request.Request(endpoint + '/zip', headers=headers), timeout=60):
            raise ValueError('expected an authenticated API redirect to immutable artifact storage')
    except urllib.error.HTTPError as error:
        require(error.code == 302, 'artifact API did not return the expected redirect')
        location = error.headers.get('Location', '')
    parsed = urllib.parse.urlsplit(location)
    host = (parsed.hostname or '').lower()
    require(parsed.scheme == 'https' and not parsed.username and not parsed.password
            and (host.endswith('.blob.core.windows.net') or host.endswith('.actions.githubusercontent.com')
                 or host.endswith('.githubusercontent.com')),
            'unexpected artifact storage redirect host')
    packed = output / 'artifact.zip'
    # Authentication is sent only to api.github.com. Never save or print the signed storage URL.
    try:
        with opener.open(urllib.request.Request(location, headers={'User-Agent': headers['User-Agent']}),
                         timeout=120) as response, packed.open('xb') as sink:
            digest = hashlib.sha256()
            count = 0
            while chunk := response.read(1024 * 1024):
                sink.write(chunk)
                digest.update(chunk)
                count += len(chunk)
                require(count <= pin['zip_bytes'], 'std-client ZIP exceeds its frozen size')
        require(count == pin['zip_bytes'] and digest.hexdigest() == pin['zip_sha256'],
                'std-client whole ZIP identity differs')
    except BaseException as error:
        # The usual HTTP exception string can contain a signed storage URL.
        raise RuntimeError('std-client ZIP transport/identity failed: ' + type(error).__name__) from None
    expected = {'link.json', 'fixed-phase-client', 'runner.stdout.log', 'runner.stderr.log'}
    members = {}
    extract = output / 'files'
    extract.mkdir()
    with zipfile.ZipFile(packed) as archive:
        entries = archive.infolist()
        require(len(entries) == 4 and {info.filename for info in entries} == expected,
                'std-client artifact must contain exactly its four root members')
        for info in entries:
            require(not info.is_dir() and not stat.S_ISLNK(info.external_attr >> 16)
                    and 0 <= info.file_size <= 16 * 1024 * 1024,
                    'invalid std-client ZIP member')
            target = extract / info.filename
            with archive.open(info) as stream, target.open('xb') as sink:
                shutil.copyfileobj(stream, sink)
            require(target.stat().st_size == info.file_size, 'std-client member length differs')
            members[info.filename] = dict(identity(target), crc32=info.CRC,
                                          full_stream_crc_checked=True)
    binary = extract / 'fixed-phase-client'
    require(members[binary.name]['bytes'] == pin['binary_bytes']
            and members[binary.name]['sha256'] == pin['binary_sha256'], 'std-client ELF body differs')
    with binary.open('rb') as stream:
        require(stream.read(4) == b'\x7fELF', 'std-client body is not an ELF')
    receipt = read(extract / 'link.json')
    source_pins = read(HERE / 'driver-sources.json')
    stage = receipt['runner']
    require(receipt['schema'] == 'pr158-compiled-body-fixed-phase-std-link-r1'
            and receipt['complete'] is True and receipt['failure'] is None
            and receipt['product_builds_executed'] is False and receipt['client_executed'] is False
            and receipt['embedded_enabled'] is False and receipt['compiler_invocations'] == 1
            and receipt['sources'] == source_pins
            and receipt['input_source']['sha256'] == sha(HERE / 'driver-sources.json')
            and receipt['input_source']['bytes'] == (HERE / 'driver-sources.json').stat().st_size
            and receipt['raw_quiescent'] is True
            and receipt['archive_policy'] == 'all_owned_link_outputs',
            'actual std-client compile/source/ownership receipt differs')
    compiler = receipt['compiler']
    require('release: 1.100.0\n' in compiler['version']
            and 'commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\n' in compiler['version']
            and 'host: x86_64-unknown-linux-gnu\n' in compiler['version'],
            'std-client actual compiler differs')
    command = receipt['command']
    require(len(command) == 19 and command[0] == compiler['path']
            and command[1:16] == ['-C', 'opt-level=3', '-C', 'codegen-units=1',
                '-C', 'lto=thin', '-C', 'debuginfo=1', '--edition=2024',
                '--check-cfg', 'cfg(wire_only)', '--check-cfg', 'cfg(embedded_commands)',
                '--cfg', 'wire_only']
            and Path(command[16]).parts[-2:] == ('driver', 'driver.rs')
            and command[17] == '-o' and command[18] == receipt['binary']['path']
            and Path(command[18]).name == 'fixed-phase-client',
            'actual std-only command/flags/input/output differs')
    require(stage['command'] == command and stage['complete'] is True and stage['exit_code'] == 0
            and stage['timed_out'] is False and stage['interruption'] is None
            and stage['waited'] is True and stage['quiescent'] is True
            and receipt['binary']['sha256'] == pin['binary_sha256']
            and receipt['binary']['bytes'] == pin['binary_bytes']
            and not any(receipt['environment'].values()),
            'actual linker exit/cleanup/body contract differs')
    require(all(sha(HERE / name) == row['sha256'] and (HERE / name).stat().st_size == row['bytes']
                for name, row in source_pins.items()), 'new runtime client sources differ from the linked sources')
    binary.chmod(0o755)
    result = dict(schema='pr158-compiled-body-existing-std-client-import-r1',
        complete=True, original_artifact=pin, metadata=identity(output / 'artifact-metadata.json'),
        whole_zip=identity(packed), members=members, binary=identity(binary),
        actual_link_receipt=identity(extract / 'link.json'), actual_receipt=receipt,
        compiler_invocations_in_measurement_job=0, product_builds_in_measurement_job=0,
        original_link_scope='Actual std type/link gate only; no earlier driver or product execution',
        signed_URL_retained=False)
    save(output / 'import.json', result)
    print(json.dumps(dict(event='actual_std_client_link_receipt', imported=result), sort_keys=True), flush=True)
    return result
