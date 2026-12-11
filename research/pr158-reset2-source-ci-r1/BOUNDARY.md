# Reset-2 source and retrieved-CI checkpoint

This package preserves the existing files at this new acquisition. It does not
recover, replace, or synthesize vanished local build artifacts or performance
samples. The reconstructed-benchmark-sources-r1 directory is explicitly a
post-reset source reconstruction. Its old R3 common.py text matches its recorded
historical hash; its R4 draft is a new source identity, not a historical freeze.

The Lua and Search CI directories retain newly retrieved remote logs, job and
artifact metadata, small metadata-only ZIPs, source excerpts, and their review
records. Their precise remote source/build scopes remain in those records. Their
presence does not make them local benchmark data or prove a new performance gain.

The final 90-cell outline run was interrupted. Prior uncheckpointed 96-cell and
144-cell samples are not recreated from summaries. No original failed build,
upload failure, source-only limitation, or unknown result is rewritten here.

No product, compiler, benchmark, or recovered helper was run while making this
package. Only existing text/small ZIP contents were read, hashed, packed and
round-trip checked. The eight reconstructed files remain unchanged. The R4
source generator has not been run and the full new fourteen-file bundle has not
yet been generated. Restoration requires the fourteen exact pinned R3 inputs.

Excluded: recovery/artifacts/, ELF and other compiled outputs, private caches,
all lost runtime samples, and any signed download URL. Every included text and
every inner member of the four metadata ZIPs was scanned before archiving. No
redaction was needed; included source files are byte-identical to their snapshot.

inventory.json records exact included paths, sizes and SHA256 values. The outer
receipt records archive integrity. This is a preservation record, not additional
semantic validation of the retrieved CI evidence or performance acceptance.
