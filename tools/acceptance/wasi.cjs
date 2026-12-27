// Run a Rust test executable with WASI clocks and randomness, without filesystem access.
const { WASI } = require("node:wasi");
const { readFileSync } = require("node:fs");
const wasi = new WASI({ version: "preview1", args: [...process.argv.slice(2), "--test-threads=1"] });
const moduleBytes = readFileSync(process.argv[2]);
const instance = new WebAssembly.Instance(new WebAssembly.Module(moduleBytes), wasi.getImportObject());
process.exitCode = wasi.start(instance);
