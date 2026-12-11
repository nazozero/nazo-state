"""Expose preserved member bytes without pretending to reproduce an original ZIP.

Only this reader knows the CAS container layout. Numerical calculations remain
in verify_zip.py / independent_base.py. No archived source is imported/executed.
"""
import hashlib
import json
from pathlib import Path, PurePosixPath
import tarfile


class MemberPath:
    def __init__(self, archive, at=''):
        self.archive = archive
        self.at = at

    def __truediv__(self, part):
        if not isinstance(part, str):
            part = str(part)
        joined = str(PurePosixPath(self.at) / part)
        return MemberPath(self.archive, joined)

    def read_bytes(self):
        item = self.archive.members[self.at]
        assert not item['is_dir']
        return self.archive.blobs[item['sha256']]

    def read_text(self):
        return self.read_bytes().decode('utf-8')

    def __str__(self):
        return self.archive.logical_name + ':' + self.at


class MemberArchive:
    def __init__(self, artifact, blobs):
        self.artifact = artifact
        self.logical_name = artifact['github_name']
        self.members = {x['path']: x for x in artifact['members']}
        assert len(self.members) == len(artifact['members'])
        self.blobs = blobs

    def namelist(self):
        return list(self.members)

    def root(self):
        return MemberPath(self)


class EvidenceStore:
    def __init__(self, manifest_path):
        self.path = Path(manifest_path)
        self.manifest = json.loads(self.path.read_text())
        assert self.manifest['schema'] == 'nazo-pr158-e-cas-v1'
        cas = self.path.parent / self.manifest['cas']['filename']
        assert cas.name == self.manifest['cas']['filename']
        with cas.open('rb') as stream:
            assert hashlib.file_digest(stream,'sha256').hexdigest() == self.manifest['cas']['sha256']
        assert cas.stat().st_size == self.manifest['cas']['bytes']
        self.blobs = {}
        with tarfile.open(cas, 'r|xz') as tar:
            for item in tar:
                assert item.isfile() and item.name.startswith('sha256/')
                digest = item.name.removeprefix('sha256/')
                assert len(digest)==64 and set(digest)<=set('0123456789abcdef')
                assert digest not in self.blobs
                stream = tar.extractfile(item)
                assert stream is not None
                data = stream.read()
                assert len(data)==item.size and hashlib.sha256(data).hexdigest()==digest
                self.blobs[digest]=data
        artifacts = self.manifest['artifacts']
        assert len({a['artifact_id'] for a in artifacts}) == len(artifacts)
        referenced=set()
        member_count=member_bytes=0
        for artifact in artifacts:
            assert len({x['path'] for x in artifact['members']})==len(artifact['members'])
            for member in artifact['members']:
                assert not member['path'].startswith('/') and '..' not in member['path'].split('/')
                data=self.blobs[member['sha256']]
                assert len(data)==member['bytes']
                if member['is_dir']:assert data==b''
                referenced.add(member['sha256'])
                member_count+=1
                member_bytes+=len(data)
            assert len(artifact['members'])==artifact['member_count']
            assert sum(x['bytes'] for x in artifact['members'])==artifact['member_bytes']
        assert referenced==set(self.blobs), 'Missing or unreferenced CAS object'
        totals=self.manifest['totals']
        assert member_count==totals['members'] and member_bytes==totals['member_bytes']
        assert len(self.blobs)==totals['unique_objects']
        assert sum(map(len,self.blobs.values()))==totals['unique_bytes']

    def archive(self, artifact_id):
        matches=[a for a in self.manifest['artifacts'] if a['artifact_id']==int(artifact_id)]
        assert len(matches)==1
        return MemberArchive(matches[0],self.blobs)


def open_artifact(manifest_path, artifact_id):
    return EvidenceStore(manifest_path).archive(artifact_id)
