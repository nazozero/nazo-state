# First demand failure: retained compiler outputs and source bindings

Original study run **48839008374**, head `7e98d1d499cf23cafb4a4dce5ac444403b744f27`, remains **failed/partial**. This review preserves that outcome. It does not accept any performance cell or independently claim the public test stdout has been parsed.

## Verified byte and source identity

- The frozen isolated inspection run **48847522485** at `29b69a7a861e9f5fc8074344740829c8634491b2` streamed the original **545,493,354-byte ZIP**, SHA-256 `97b70c83dc6267452716157bbf935b303e826b9f10c95d99dbb2953f2929c365`. It completely hashed **307/307 members**, totaling **2,557,478,695 uncompressed bytes**. No original large body was downloaded again into the shared environment.
- This local independent reader verified **272 byte/command bindings with zero findings** against the isolated member index, original manifest and original identity files. All **four retained server/driver objects and ten runtime rlibs** exist and match their actual full member byte counts and SHA-256 values. All **46 original command stdout/stderr streams** have matching recorded and independently streamed member identities.
- A separate native Git comparison verified **480 source bindings with zero findings**: all **220 common source/evidence members**, all seven common Rust driver source files, exact product trees, unchanged public oracle/Cargo inputs across arms, the six-file production leaf boundary, and the original candidate diff hash. The native source release profile is debug1/ThinLTO/CGU1. Raw Cargo and rustc log content is still needed to independently validate actual compilation.

## Four retained measured objects

| Arm | Object | Bytes | SHA-256 |
|---|---|---:|---|
| candidate | driver | 258,089,896 | `e32fec2c72f43a8c5c647ce0b1a6b1749d705c0ba080a90fe39c32b2b9eda795` |
| candidate | server | 355,634,960 | `2dd4d7dbdb34d7b6493e692b1039e9da3a3c4e4189633daf801586443ce24e3a` |
| parent | driver | 257,304,176 | `8d1a55fb05e5a500ade050cd3fc7f4559aeb3c4780ff35facb0d64278e6252af` |
| parent | server | 355,514,464 | `bab34037f2decbd98c66d24a21a44d64cd636a4f174ff4c75ffa6e2eff9293c0` |

All ten rlib identities and their original compiler/retained paths are preserved in `compiled-body-bindings.json`. The server rlib differs between the arms; the other four runtime rlibs have the same bytes/SHA across arms.

## What can be reused, and the remaining gate evidence

These exact original objects have stable, independently rehashed byte identities, so future isolated work can select and copy these same objects while recording the new execution environment and command paths. The source input binding is to the original frozen trees. This review does not authorize an unrecorded driver rebuild, changed Rust source, or a renamed continuation of the failed panel. Any new experiment needs its own identity and a complete original-protocol AA admission before AB.

The minimal remaining original raw-read list contains **22 files totaling 1,744,762 bytes**: each arm’s actual Cargo artifact/message streams, rustc invocation stream, oracle-runtime comparison, source-manifest outputs, and both exact-test stdout/listings. Those files were fully hashed in the original isolated inspection and their recorded hashes agree, but they were not selected into this small package. The original manifest records exit 0 for both arms’ public oracle build and four exact executions; that is retained evidence, not yet our independent stdout-content validation.

The original archive **does not retain the four public-oracle test ELF bodies**. Their recorded SHA values and Cargo paths can be audited, but cannot be independently rehashed from this archive. The four measured objects and ten rlibs were actually present and fully streamed; their ELF/ar magic was not separately inspected by the diagnostic-only tool. No product executable was run by these readers.

## Files and scope

- `compiled-body-bindings.json`: all original compiled body hashes, every exact stdout hash binding, and the precise missing raw-read list.
- `native-source-bindings.json`: all common member ↔ native Git source bindings and unchanged public/Cargo source identities.
- `bind_initial_bodies.py` and `bind_initial_sources.py` in the parent directory: independent readers; neither imports producer validation functions.

The first row’s actual driver/protocol mismatch is being reviewed separately by the engine researcher. This report makes no causal inference about that error from build success, execution duration or object hashes.
