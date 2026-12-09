fn main() {
    let files = [
        "regcomp",
        "regerror",
        "regexec",
        "tre-ast",
        "tre-compile",
        "tre-filter",
        "tre-match-backtrack",
        "tre-match-parallel",
        "tre-mem",
        "tre-parse",
        "tre-stack",
        "xmalloc",
    ];
    let mut build = cc::Build::new();
    build
        .include("vendor/local_includes")
        .include("vendor/lib")
        .define("TRE_REGEX_T_FIELD", "value")
        .std("c11")
        .file("src/bridge.c");
    for file in files {
        build.file(format!("vendor/lib/{file}.c"));
    }
    build.compile("nazo_tre");
    println!("cargo:rerun-if-changed=vendor");
    println!("cargo:rerun-if-changed=src/bridge.c");
}
