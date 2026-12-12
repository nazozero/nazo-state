"""Resume only missing P links; inherit the original fresh N build controls."""
from pathlib import Path
import shutil

import common as c
from origin import Origin, artifact_metadata


class ResumeBuild(c.stock.Build):
    def build(self, role):
        c.require(role == 'candidate', 'the original P product must never be rebuilt')
        return super().build(role)

    def command(self, label, argv, **kwargs):
        environment = kwargs.get('env')
        try:
            return super().command(label, argv, **kwargs)
        finally:
            if environment is not None and 'CARGO_PKG_VERSION' in environment:
                path = self.output/'commands'/f'{self.sequence:03}-{label}.json'
                if path.is_file():
                    record = c.read(path)
                    record['actual_explicit_compile_environment'] = dict(CARGO_PKG_VERSION=environment['CARGO_PKG_VERSION'])
                    c.save(path,record)

    def runtime_inputs(self, role, names):
        if role == 'baseline':
            return {name:item['actual_path'] for name,item in self.origin.selected(names).items()}
        return super().runtime_inputs(role,names)

    def version(self, role):
        if role == 'baseline':
            return self.origin.package,self.origin.version_ref
        paths = list((self.output/'commands').glob('*-metadata-candidate.stdout'))
        c.require(len(paths) == 1, 'candidate metadata command is missing or ambiguous')
        return c.service_version(c.read(paths[0]),self.manifests[role]), c.ref('new',self.output,paths[0])

    def link_demand_driver(self, role):
        manifest = self.manifests[role]
        selected = self.runtime_inputs(role,c.stock.EXTERNS)
        package, metadata = self.version(role)
        directories = sorted({str(Path(path).parent) for item in manifest['artifacts'] for path in item['filenames']})
        binary = self.work/'drivers'/role/'demand-driver'
        binary.parent.mkdir(parents=True,exist_ok=True)
        argv = [self.compiler,*c.stock.contracts.DRIVER_FLAGS,'--crate-name','lua_path_bench']
        argv += [x for directory in directories for x in ('-L','dependency='+directory)]
        argv += [x for name,path in selected.items() for x in ('--extern',name+'='+path)]
        argv += [str(c.STOCK/'demand-driver/lua_path_bench.rs'),'-o',str(binary)]
        self.command(role+'-demand-driver',argv,env=dict(self.env,CARGO_PKG_VERSION=package['version']))
        record = self.retain_binary(binary,self.output/'builds'/role/'bin/demand-driver',role+'-demand-driver',elf=True)
        record.update(actual_command=argv,linked_rlibs={name:manifest['linked_rlibs'][name]['sha256'] for name in c.stock.EXTERNS},
            measured=False,source_commit='7e98d1d499cf23cafb4a4dce5ac444403b744f27',
            package_version=dict(package=package,metadata=metadata,actual_environment=dict(CARGO_PKG_VERSION=package['version'])))
        manifest['binaries']['demand-driver'] = record
        c.save(self.output/'builds'/role/'manifest.json',manifest)

    def retain_toolchain(self):
        sysroot = Path(self.command('resume-sysroot',[self.compiler,'--print','sysroot']).read_text().strip()).resolve()
        library = Path(self.command('resume-target-libdir',[self.compiler,'--print','target-libdir']).read_text().strip()).resolve()
        paths = sorted({*library.glob('*.rlib'),*library.glob('*.so'),*sysroot.glob('lib/librustc_driver*.so'),
                        *sysroot.glob('lib/libLLVM*.so*')})
        c.require(paths and all(path.resolve().is_relative_to(sysroot) for path in paths), 'installed toolchain inventory is missing')
        files = {str(path.relative_to(sysroot)):dict(bytes=path.stat().st_size,sha256=c.digest(path)) for path in paths}
        linkers = {}
        for name in ('cc','ld','ldd'):
            found = shutil.which(name)
            c.require(found is not None, 'required host linker/runtime tool is missing: '+name)
            path = Path(found).resolve()
            version = self.command('resume-'+name+'-version',[str(path),'--version']).read_text()
            linkers[name] = dict(path=str(path),bytes=path.stat().st_size,sha256=c.digest(path),version=version)
        record = dict(schema='pr158-typed-resume-installed-toolchain-v1',compiler=self.compiler_identity,
            rustc=self.rustc,cargo=self.cargo,sysroot=str(sysroot),target_libdir=str(library),files=files,host_tools=linkers,
            historical_launcher_and_vv_equal=True,historical_full_sysroot_equality_claimed=False,
            note='Old R2 did not retain its complete sysroot/CRT/linker identity; new P extra links and N share this installed toolchain.')
        c.save(self.output/'installed-toolchain.json',record)

    def baseline_view(self):
        old = self.origin.manifest
        selected = self.origin.selected(c.stock.EXTERNS)
        # This is explicitly a new execution/link view, not a relocated copy of
        # the historical compiler manifest. Original roots/argv remain in origin.
        view = {key:old[key] for key in ('source','profile','rustc','cargo','cargo_config','native_shards','driver_source_sha256')}
        view.update(schema='pr158-typed-resume-baseline-link-view-v1',origin=self.origin.proof(),
            baseline_product_rebuilt=False,complete=False,extra_inputs_complete=False,
            artifacts_are_only_relocated_search_inputs=True,
            artifacts=[dict(filenames=[item['actual_path'] for item in selected.values()])],
            linked_rlibs={name:dict(path=item['actual_path'],source_path=item['old_path'],
                retained_path=item['retained']['path'],bytes=item['retained']['bytes'],sha256=item['retained']['sha256'],
                input_reference=item['retained'],relocation=item) for name,item in selected.items()},binaries={})
        for kind,reference in self.origin.binaries.items():
            view['binaries'][kind] = dict(path=str(self.origin.root/reference['path']),retained_path=reference['path'],
                bytes=reference['bytes'],sha256=reference['sha256'],input_reference=reference,
                historical_record='builds/baseline/manifest.json#binaries.'+kind)
        probe = self.command('baseline-shards',[view['binaries']['native-driver']['path'],'shards'],
                             timeout=30,cpus=self.topology['server_cpus'])
        view['historical_native_shards'] = old['native_shards']
        view['native_shards'] = int(probe.read_text().strip())
        view['current_native_shards_probe'] = c.ref('new',self.output,probe)
        self.manifests['baseline'] = view
        c.save(self.output/'builds/baseline/manifest.json',view)
        self.link_demand_driver('baseline')
        # Same original oracle implementation, direct externs and commands;
        # runtime_inputs above supplies only the explicit origin relocation.
        self.cache_oracles('baseline')
        view.update(complete=True,extra_inputs_complete=True)
        c.save(self.output/'builds/baseline/manifest.json',view)
        self.shared_wire()

    def run(self):
        cfg = c.approve(c.read(self.args.review))
        initial = c.inputs()
        artifact_metadata(c.read(self.args.origin_artifact_metadata),c.read(self.args.origin_run_metadata))
        self.origin = Origin(self.args.origin)
        c.save(self.output/'origin-reference.json',self.origin.proof())
        super().preflight()
        c.require(self.rustc == self.origin.pin['rustc'] and self.cargo == self.origin.pin['cargo']
                  and all(self.compiler_identity[key] == self.origin.pin['compiler_elf'][key] for key in ('bytes','sha256')),
                  'installed compiler launcher/version differs from original P')
        self.plan.update(schema='pr158-typed-lifecycle-resume-build-v1',resume_inputs=initial,
            origin=self.origin.proof(),baseline_product_rebuild=False,source_review_sha256=c.digest(self.args.review))
        c.save(self.output/'plan.json',self.plan)
        self.plan_sha256 = c.digest(self.output/'plan.json')
        self.retain_toolchain()
        self.baseline_view()
        self.independent_arm('candidate')
        self.manifests['candidate']['binaries']['wire-driver'] = self.manifests['baseline']['binaries']['wire-driver']
        c.save(self.output/'builds/candidate/manifest.json',self.manifests['candidate'])
        self.validate_builds()
        self.release_target('candidate')
        c.require(c.inputs() == initial, 'resume inputs changed during linking/building')
        for name,pin in self.origin.pin['files'].items():
            c.file_at(self.origin.root,name,pin)
        binaries = {}
        for role,manifest in self.manifests.items():
            binaries[role] = {kind:item.get('input_reference') or c.ref('new',self.output,item['path'])
                              for kind,item in manifest['binaries'].items()}
        n = self.manifests['candidate']
        candidate_validation = dict(profile=c.stock.contracts.PROFILE,compiler_elf=self.compiler_identity,
            build_anchors=dict(candidate=n['build_anchors']),
            build_manifests=dict(candidate=c.digest(self.output/'builds/candidate/manifest.json')),
            binaries=dict(candidate={kind:dict(path=item['retained_path'],bytes=item['bytes'],sha256=item['sha256'])
                for kind,item in n['binaries'].items()}),link_inputs=dict(candidate=n['retained_link_inputs']),
            cache_oracles=dict(candidate=n['cache_oracles']))
        receipt = dict(schema=c.SCHEMA,sources=cfg['sources'],profile=c.stock.contracts.PROFILE,
            controller_inputs=initial,stock_inputs=c.stock.input_identities(),producer=dict(head=self.plan['infra_head'],tree=self.plan['infra_tree']),
            build_plan_sha256=self.plan_sha256,origin=self.origin.proof(),
            origin_reference_sha256=c.digest(self.output/'origin-reference.json'),
            baseline_view_sha256=c.digest(self.output/'builds/baseline/manifest.json'),candidate_validation=candidate_validation,
            installed_toolchain_sha256=c.digest(self.output/'installed-toolchain.json'),compiler_elf=self.compiler_identity,
            binaries=binaries,build_topology=self.topology,source_review_sha256=c.digest(self.args.review),
            performance_accepted=False,timing_windows=0,baseline_product_rebuilt=False)
        c.save(self.output/'receipt.json',receipt)
        self.state.update(status='READY_FOR_MACHINE_QUALIFICATION',stage='extra-links-and-candidate-complete',timing_windows=0)
        c.save(self.output/'status.json',self.state)
        return receipt
