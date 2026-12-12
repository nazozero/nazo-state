# Ordinary Native service bridge artifact pair

This is an identity-only adaptation of ordinary helper c01491cfa67788f168d52d4a16c38958efdd851c, tree 811b4fd54cad4886eb2317b6afc1a873422f15cd. Executable build/common/CI sources invert byte-for-byte after restoring the fixed source identities and experiment labels. All original drivers, Lua fixtures, panel/smoke/measurement scripts and bounded rustc owner stay unchanged; bounded_rustc.sh remains 100755.

The common source is 1e41e9ddb74845368adb4f6f3f2448ba2b998e4f; candidate is 5ae8467b2eafd07c776244ac1ee3727566fc2614. Both have sole parent 3213d1caf9c53f4765212f7211ca6ac4badfb5c7, whose parent is c776ac89d4a645539c3fa47358a83733aeb9d73c. Both arms already contain the same Native singleton production mechanism and original core oracles. Two new server oracle files are identical. The only new production difference is service Memory::Engine::put.

The normal Rust1.100 release contract remains O3, debug1, ThinLTO, CGU1, jobs1 and complete default service features, with exactly five original drivers and six ELF bodies per arm. This is not a native-only or reduced-feature substitute for TCP/embedded validation. No codegen override is added.

The separate semantic plan has 44 positives and two assertion-specific mutation controls. Its results are not yet claimed. Prior f1/c776 Native-only measurements remain tied to their original identities; the queue8 adverse cells are not erased or relabelled. No compilation, product execution, benchmark, adoption, PR mutation or merge is performed by this source preparation.
