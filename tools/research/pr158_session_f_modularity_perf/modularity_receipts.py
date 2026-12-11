"""Exact same-source full/reduced build contracts; never infer feature/profile from filenames."""
import hashlib
import json
from pathlib import Path
from modularity_contract import BASE, SCHEMA, EMPTY_SHA256, CORE, SERVICE, PROFILE_ENV, WIRE_CODEGEN, WIRE_SCHEMA, cargo_arguments

def require(condition, message):
    if not condition:
        raise RuntimeError(message)

def dependency_artifacts(all_artifacts):
    selected=[a for a in all_artifacts if a.get('target',{}).get('name') in ('nazo_state','nazo_state_server','nazo-state-server')]
    first_party={a['package_id'] for a in selected}
    return sorted([dict(package_id=a['package_id'],target=a['target']['name'],kind=a['target']['kind'],
                       features=sorted(a['features']),profile=a['profile']) for a in all_artifacts
                   if a['package_id'] not in first_party], key=lambda a:json.dumps(a,sort_keys=True))

def receipt_contract(receipt):
    require(receipt.get('schema')==SCHEMA, 'requires original modularity build schema')
    arm=receipt.get('capability_arm')
    require(arm in SERVICE, 'unknown capability arm')
    require(receipt.get('complete') is True and receipt.get('exit_code')==0 and receipt.get('sources_unchanged') is True,
            'build incomplete or source changed')
    require(receipt.get('head')==BASE and receipt.get('source_diff_sha256')==EMPTY_SHA256
            and receipt.get('source_status_clean') is True, 'source must be clean pinned b266 for both arms')
    sources=receipt.get('source_sha256')
    require(isinstance(sources,dict) and all(sha256(v) for v in sources.values())
            and all(k in sources for k in ('Cargo.toml','Cargo.lock','crates/nazo-state-server/Cargo.toml')),
            'source map missing native/core/service feature manifests')
    env=receipt['environment']
    require(all(env.get(k)==v for k,v in PROFILE_ENV.items()) and env.get('CARGO_BUILD_JOBS')=='2'
            and env.get('CARGO_INCREMENTAL')=='0' and env.get('CARGO_TARGET_DIR'), 'O3/off/0/CGU128/jobs2/incremental0 required')
    require(not any(k.startswith('CARGO_PROFILE_') and k not in PROFILE_ENV for k in env)
            and not any(env.get(k) for k in ('RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER')),
            'unrecorded profile/rustc override')
    command=receipt['command']
    require(isinstance(command,list) and Path(command[0]).name=='cargo' and command[1:]==cargo_arguments(arm),
            'only exact full/default or reduced feature command is permitted')
    actual={}; normalized=[]
    for target,kind in (('nazo_state','lib'),('nazo_state_server','lib'),('nazo-state-server','bin')):
        matches=[a for a in receipt['artifacts'] if a['target']['name']==target and a['target']['kind']==[kind]]
        require(len(matches)==1, 'exactly one production artifact required for '+target)
        item=matches[0];features=feature_list(item.get('features'),target);expected=CORE[arm] if target=='nazo_state' else SERVICE[arm]
        require(features==expected, 'actual capability feature union differs for '+target)
        profile=item['profile']
        require(profile.get('opt_level')=='3' and profile.get('debuginfo')==0 and profile.get('debug_assertions') is False
                and profile.get('test') is False and item['target'].get('edition')=='2024', 'production artifact profile mismatch: '+target)
        actual[target]=item
        normalized.append(dict(target=target,kind=[kind],edition='2024',profile=profile))
    require(actual['nazo-state-server'].get('executable'), 'actual production binary executable missing')
    deps=receipt['frozen_dependencies'];outputs={}
    require(isinstance(deps,dict) and deps and all(Path(n).name==n and n.endswith(('.rlib','.so')) and sha256(s) for n,s in deps.items()),'invalid frozen dependency map')
    for role,target in (('core_rlib','nazo_state'),('service_rlib','nazo_state_server')):
        item=receipt[role];name=Path(item['path']).name
        require(item['features']==actual[target]['features'] and sha256(item['sha256']) and deps.get(name)==item['sha256'], 'core/service output not bound to feature union and frozen map')
        require(name in {Path(p).name for p in actual[target]['filenames'] if p.endswith('.rlib')},'core/service output is not actual Cargo artifact')
        outputs[name]=item['sha256']
    external={n:s for n,s in deps.items() if n not in outputs}
    require(len(outputs)==2 and external, 'dependency closure beyond two first-party libraries required')
    return dict(schema=SCHEMA, capability_arm=arm, source=dict(head=receipt['head'],head_tree=receipt['head_tree'],
                 source_diff_sha256=receipt['source_diff_sha256'],source_sha256=sources),
                profile=dict(opt_level=3,lto='off',debuginfo=0,codegen_units=128),
                rustc=compiler_identity(receipt['rustc']), compiler_environment=env,
                repo=receipt['repo'], production_profiles=normalized,
                actual_features={n:actual[n]['features'] for n in actual},
                dependency_artifacts=receipt['dependency_artifacts'],frozen_dependency_sha256=external)

def identify(binary, receipt_path, h):
    receipt,receipt_sha=read_receipt(receipt_path)
    contract=receipt_contract(receipt)
    actual=h.common.digest(binary)
    require(actual==receipt['server']['sha256'] and Path(receipt['server']['path']).resolve()==binary.resolve(), 'server ELF differs from original build receipt')
    messages=receipt_path.parent/'build.jsonl'
    require(h.common.digest(messages)==receipt['cargo_messages_sha256'], 'original Cargo JSON changed')
    all_artifacts=[a for l in messages.read_text().splitlines() if (a:=json.loads(l)).get('reason')=='compiler-artifact']
    selected=[a for a in all_artifacts if a['target']['name'] in ('nazo_state','nazo_state_server','nazo-state-server')]
    require(selected==receipt['artifacts'] and dependency_artifacts(all_artifacts)==receipt['dependency_artifacts'], 'recorded feature union contradicts actual Cargo artifacts')
    checked={};directory=Path(receipt['dependency_directory'])
    for name,expected in receipt['frozen_dependencies'].items():
        path=directory/name
        require(h.common.digest(path)==expected, 'frozen dependency differs from receipt: '+name)
        checked[str(path)]=expected
    for role in ('core_rlib','service_rlib'):
        require(Path(receipt[role]['path']).resolve()==(directory/Path(receipt[role]['path']).name).resolve(), 'library must use verified frozen dependency file')
    return dict(binary=str(binary),sha256=actual,receipt_schema=SCHEMA,receipt_path=str(receipt_path),
                receipt_sha256=receipt_sha,receipt=receipt,source=contract['source'],contract=contract,
                verified_dependency_files=checked,wire_driver_sha256=None)

def require_comparable(identities):
    left,right=(identities[k]['contract'] for k in ('baseline','candidate'))
    require(left['capability_arm']=='full' and right['capability_arm']=='reduced','baseline must be full and candidate reduced')
    # Every feature list was checked against its exact arm; remove only that
    # declared experiment variable. All sources/profiles/dependencies must match.
    varying={'capability_arm','actual_features'}
    changed=[k for k in left.keys()|right.keys() if k not in varying and left.get(k)!=right.get(k)]
    require(not changed,'same-source capability comparison drift: '+', '.join(sorted(changed)))
def compiler_identity(value):
    require(isinstance(value, str) and value.startswith("rustc "), "receipt lacks rustc -Vv identity")
    fields = dict(line.split(": ", 1) for line in value.splitlines() if ": " in line)
    require(all(fields.get(k) for k in ("commit-hash", "host", "release", "LLVM version")),
            "compiler identity must retain commit-hash, host, release and LLVM version")
    return value.strip()

def feature_list(value, label):
    require(isinstance(value, list) and value and all(isinstance(v, str) and v for v in value),
            f"missing complete feature list: {label}")
    require(len(value) == len(set(value)), f"duplicate feature in {label}")
    return sorted(value)

def sha256(value):
    return isinstance(value, str) and len(value) == 64 and all(c in "0123456789abcdef" for c in value)

def read_receipt(path):
    raw = path.read_bytes()
    value = json.loads(raw)
    require(isinstance(value, dict), f"receipt must be a JSON object: {path}")
    return value, hashlib.sha256(raw).hexdigest()

def std_wire_command(receipt):
    command = receipt.get("command")
    require(isinstance(command, list) and len(command) > 1 and all(isinstance(v, str) for v in command)
            and Path(command[0]).name == "rustc", "wire receipt must record a direct rustc argument array")
    codegen, cfgs, edition, positional, output = {}, [], None, [], None
    args = iter(command[1:])
    for arg in args:
        if arg == "-C" or arg.startswith("-C"):
            value = next(args, "") if arg == "-C" else arg[2:]
            key, sep, value = value.partition("=")
            require(sep and key not in codegen, "ambiguous or duplicate wire codegen option")
            codegen[key] = value
        elif arg == "--cfg" or arg.startswith("--cfg="):
            cfgs.append(next(args, "") if arg == "--cfg" else arg.split("=", 1)[1])
        elif arg == "--edition" or arg.startswith("--edition="):
            require(edition is None, "duplicate wire edition option")
            edition = next(args, "") if arg == "--edition" else arg.split("=", 1)[1]
        elif arg == "--check-cfg":
            require(next(args, ""), "missing --check-cfg value")
        elif arg.startswith("--check-cfg="):
            pass
        elif arg == "-o":
            require(output is None, "duplicate wire output")
            output = next(args, "")
        elif arg.startswith("-"):
            raise RuntimeError(f"wire command option needs an explicit contract extension: {arg}")
        else:
            positional.append(arg)
    require(edition == "2024" and cfgs == ["wire_only"],
            "unmodified driver.rs must be compiled with edition 2024 and exactly --cfg wire_only")
    require(all(codegen.get(k) == v for k, v in WIRE_CODEGEN.items())
            and set(codegen) <= WIRE_CODEGEN.keys() | {"debug-assertions"}
            and codegen.get("debug-assertions", "off") in ("off", "no", "false"),
            "wire command must explicitly use O3/LTO-off/debug-0/CGU-128 without debug assertions")
    require(positional == [receipt["source"]["path"]] and output == receipt["binary"]["path"],
            "wire command source/output do not match the independent wire receipt")
    return dict(edition=edition, cfg=cfgs, codegen=codegen)

def identify_wire(binary, receipt_path, identities, h):
    actual = h.common.digest(binary)
    source_sha = h.common.digest(h.paths[-1])
    if receipt_path is None:
        roles = [k for k, v in identities.items() if v["wire_driver_sha256"] == actual]
        require(roles, "shared wire ELF lacks a matching legacy binding; modularity builds require --wire-receipt")
        return dict(binary=str(binary), sha256=actual, source_sha256=source_sha,
                    receipt_schema="legacy-wire-binding", bound_to_server_receipts=roles)
    receipt, receipt_sha = read_receipt(receipt_path)
    require(receipt.get("schema") == WIRE_SCHEMA and receipt.get("complete") is True
            and receipt.get("exit_code") == 0 and receipt.get("source_unchanged") is True,
            f"independent wire receipt must be a successful, source-stable {WIRE_SCHEMA} build")
    require(isinstance(receipt.get("source"), dict) and isinstance(receipt.get("binary"), dict),
            "independent wire receipt must identify its source and binary")
    require(receipt["source"].get("sha256") == source_sha,
            "independent wire receipt source differs from the original pr158_performance/driver.rs")
    require(receipt["binary"].get("sha256") == actual, "wire ELF differs from independent wire receipt")
    require(isinstance(receipt.get("environment"), dict), "wire receipt must retain its compiler environment")
    profile = std_wire_command(receipt)
    require(all(compiler_identity(receipt["rustc"]) == identity["contract"]["rustc"]
                for identity in identities.values()), "shared wire compiler differs from production arms")
    return dict(binary=str(binary), sha256=actual, source_sha256=source_sha, receipt_schema=WIRE_SCHEMA,
                receipt_path=str(receipt_path), receipt_sha256=receipt_sha, receipt=receipt,
                contract=dict(profile=profile, rustc=compiler_identity(receipt.get("rustc")),
                              compiler_environment=receipt["environment"]))

def retain_receipts(directory, identities, wire_identity):
    """Retain original bytes, in addition to parsed receipts inside metadata."""
    directory.mkdir()
    entries = dict(identities)
    if "receipt_path" in wire_identity:
        entries["wire"] = wire_identity
    for role, identity in entries.items():
        raw = Path(identity["receipt_path"]).read_bytes()
        require(hashlib.sha256(raw).hexdigest() == identity["receipt_sha256"],
                f"{role} receipt changed after validation")
        target = directory / (role + ".json")
        target.write_bytes(raw)
        identity["retained_receipt_path"] = str(target)
