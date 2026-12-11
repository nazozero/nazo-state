"""Import only pinned historical binaries; never rebuild or execute them here."""
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import stat
import urllib.error
import urllib.parse
import urllib.request
import zipfile
import zlib

from owned import require, save


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def download(pins, destination, receipt):
    """The credential is used only on the fixed GitHub API origin."""
    expected = pins['artifact']
    api = 'https://api.github.com/repos/nazozero/nazo-state/actions/artifacts/' + str(expected['id'])
    token = os.environ.pop('GITHUB_TOKEN')
    headers = {'Authorization': 'Bearer ' + token, 'Accept': 'application/vnd.github+json',
               'X-GitHub-Api-Version': '2022-11-28'}
    opener = urllib.request.build_opener(NoRedirect)
    state = dict(complete=False, expected=expected, credential_scope='fixed GitHub API only',
                 signed_blob_request_has_authorization=False)
    save(receipt, state)
    try:
        with opener.open(urllib.request.Request(api, headers=headers), timeout=60) as response:
            metadata = json.load(response)
        require(metadata['id'] == expected['id'] and metadata['size_in_bytes'] == expected['bytes'],
                'artifact ID or size differs')
        require(metadata['digest'] == 'sha256:' + expected['sha256'] and not metadata['expired'],
                'artifact digest or expiry differs')
        require(metadata['workflow_run']['id'] == expected['run_id'], 'artifact run differs')
        # Preserve an explicit whitelist, never the signed URL or API response URLs.
        state['api_identity'] = {key: metadata[key] for key in
                                 ('id', 'size_in_bytes', 'digest', 'expired', 'created_at')}
        state['api_identity']['run_id'] = metadata['workflow_run']['id']
        try:
            opener.open(urllib.request.Request(api + '/zip', headers=headers), timeout=60)
            raise ValueError('artifact download did not return the expected redirect')
        except urllib.error.HTTPError as error:
            require(error.code == 302, 'artifact redirect has unexpected HTTP status')
            location = error.headers['Location']
        parsed = urllib.parse.urlsplit(location)
        require(parsed.scheme == 'https' and parsed.hostname and not parsed.username and not parsed.password,
                'artifact redirect is not an HTTPS blob URL')
        count, digest = 0, hashlib.sha256()
        # This separate request has no Authorization header. urllib errors are sanitized below.
        with urllib.request.urlopen(urllib.request.Request(location), timeout=60) as source:
            with destination.open('xb') as sink:
                while count < expected['bytes']:
                    data = source.read(min(1024 * 1024, expected['bytes'] - count))
                    require(data, 'truncated artifact')
                    sink.write(data)
                    digest.update(data)
                    count += len(data)
                require(not source.read(1), 'artifact exceeds its pinned size')
        state.update(bytes=count, sha256=digest.hexdigest())
        require(count == expected['bytes'] and digest.hexdigest() == expected['sha256'],
                'downloaded artifact bytes differ')
        state['complete'] = True
    except BaseException as error:
        # Exception strings from urllib can include signed query parameters: do not retain them.
        state['failure'] = {'type': type(error).__name__}
        if isinstance(error, urllib.error.HTTPError):
            state['failure']['http_status'] = error.code
        raise RuntimeError('fixed artifact import failed; see sanitized receipt') from None
    finally:
        headers.clear()
        token = None
        save(receipt, state)


def codegen(argv, binary):
    settings = []
    for i, arg in enumerate(argv):
        if arg == '-C':
            require(i + 1 < len(argv), 'truncated rustc -C')
            settings.append(argv[i + 1])
        elif arg.startswith('-C') and len(arg) > 2:
            settings.append(arg[2:])
    for item in ('opt-level=3', 'codegen-units=1', 'debuginfo=1'):
        require(settings.count(item) == 1, 'normal CGU1 compiler setting differs: ' + item)
    require(('lto=thin' in settings) if binary else
            ('linker-plugin-lto' in settings or 'lto=thin' in settings), 'LTO setting differs')
    require(not any(x.startswith(('target-cpu=', 'target-feature=', 'panic=abort',
                                  'debug-assertions=yes', 'overflow-checks=yes')) for x in settings),
            'unexpected CPU/panic/release check specialization')


def validate_manifest(role, manifest, pins):
    contract = pins['roles'][role]
    require(manifest['complete'] is True, 'incomplete original normal build')
    for key, value in contract.items():
        require(manifest[key] == value, 'original normal manifest mismatch: ' + key)
    commands = manifest['actual_rustc_commands']
    require(len(commands) == 3, 'expected three normal first-party compiler invocations')
    observed = []
    for row in commands:
        argv = row['argv']
        name = argv[argv.index('--crate-name') + 1]
        crate_type = argv[argv.index('--crate-type') + 1]
        observed.append((name, crate_type))
        codegen(argv, crate_type == 'bin')
    require(sorted(observed) == [('nazo_state', 'lib'), ('nazo_state_server', 'bin'),
                                 ('nazo_state_server', 'lib')], 'normal compiler targets differ')
    for kind in ('native-driver', 'server', 'wire-driver'):
        binary = manifest['binaries'][kind]
        pinned = pins['members'][binary['retained_path']]
        require(binary['sha256'] == pinned['sha256'] and binary['bytes'] == pinned['bytes'],
                'normal binary manifest differs: ' + kind)
    codegen(manifest['binaries']['native-driver']['actual_command'], True)
    codegen(manifest['binaries']['wire-driver']['actual_command'], True)


def extract(pins, archive, destination, evidence):
    require(archive.stat().st_size == pins['artifact']['bytes'] and sha(archive) == pins['artifact']['sha256'],
            'fixed ZIP identity changed before extraction')
    destination.mkdir(exist_ok=False)
    evidence.mkdir(exist_ok=False)
    selected = {}
    with zipfile.ZipFile(archive) as bundle:
        entries = bundle.infolist()
        names = [item.filename for item in entries]
        require(len(names) == len(set(names)), 'duplicate ZIP members')
        for item in entries:
            path = PurePosixPath(item.filename)
            require(not path.is_absolute() and '..' not in path.parts and '\\' not in item.filename,
                    'unsafe ZIP member name')
            require(not stat.S_ISLNK(item.external_attr >> 16), 'ZIP symlink rejected')
        for name, pin in pins['members'].items():
            item = bundle.getinfo(name)
            require(not item.is_dir() and item.file_size == pin['bytes'] and item.CRC == pin['crc32'],
                    'selected ZIP member metadata differs: ' + name)
            target = destination / name
            target.parent.mkdir(parents=True, exist_ok=True)
            count, crc, digest = 0, 0, hashlib.sha256()
            with bundle.open(item) as source, target.open('xb') as sink:
                while data := source.read(1024 * 1024):
                    sink.write(data)
                    count += len(data)
                    crc = zlib.crc32(data, crc)
                    digest.update(data)
            require(count == pin['bytes'] and crc == pin['crc32'] and digest.hexdigest() == pin['sha256'],
                    'selected ZIP member bytes differ: ' + name)
            if '/bin/' in name or name.endswith('/wire-driver'):
                with target.open('rb') as stream:
                    require(stream.read(4) == b'\x7fELF', 'selected binary is not ELF')
                target.chmod(0o555)
            else:
                target.chmod(0o444)
            info = target.stat()
            selected[name] = dict(pin, path=str(target.resolve()), device=info.st_dev,
                                  inode=info.st_ino, mtime_ns=info.st_mtime_ns)
    localized = {}
    for role in pins['roles']:
        path = destination / 'builds' / role / 'manifest.json'
        original = json.loads(path.read_text())
        validate_manifest(role, original, pins)
        (evidence / (role + '-original-manifest.json')).write_bytes(path.read_bytes())
        view = json.loads(path.read_text())
        for kind in ('native-driver', 'server', 'wire-driver'):
            binary = view['binaries'][kind]
            binary['path'] = selected[binary['retained_path']]['path']
        localized[role] = view
        save(evidence / (role + '-localized-manifest.json'), view)
    receipt = dict(complete=True, members=selected, total_elf_members=5,
                   product_executed=False, rebuilt=False,
                   localization='Only three binaries.*.path values per role; original manifests retained byte-exact.')
    save(evidence / 'import.json', receipt)
    return localized, receipt
