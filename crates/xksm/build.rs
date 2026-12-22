//! Compiles the vendored C core of XKS-Memory (`c/`, see `c/SOURCE.md`) into this crate. The
//! core has no SQLite since 1.0.0 (artichoke storage); it links the threads library and libm only.
//! The flags are the ones the project's own build uses: C17 without extensions, its warning set,
//! warnings as errors. SIMD code selects its instruction set per function (target attributes),
//! so no file needs extra flags.

use std::path::Path;

/// The sources of the core library, as `add_library(xksm ...)` of XKS-Memory's `CMakeLists.txt`
/// lists them, and the two files of this crate: the layout reporter and the glue for the harness.
const SOURCES: &[&str] = &[
    "src/artichoke/artichoke_simd.c",
    "src/artichoke/artichoke_store.c",
    "src/artichoke/artichoke_lex.c",
    "src/artichoke/artichoke_infini.c",
    "src/core/xksm.c",
    "src/core/config.c",
    "src/core/kv.c",
    "src/core/session.c",
    "src/core/mirror.c",
    "src/core/verify.c",
    "src/core/backup.c",
    "src/core/crypto.c",
    "src/core/sha256.c",
    "src/memory/memory.c",
    "src/memory/lifecycle.c",
    "src/scheduler/scheduler.c",
    "src/cache/cache.c",
    "src/ingest/import.c",
    "src/ingest/structured.c",
    "src/vector/kernels.c",
    "src/vector/search.c",
    "src/core/pool.c",
    "src/retrieval/lexical.c",
    "src/vector/store.c",
    "src/retrieval/hybrid.c",
    "src/retrieval/ngram_recall.c",
    "src/retrieval/stream.c",
    "src/opt/optimizer.c",
    "src/semantic/linalg.c",
    "src/semantic/sparse.c",
    "src/semantic/rsvd.c",
    "src/semantic/semantic.c",
    "src/semantic/port.c",
    "src/d1/d1_gguf.c",
    "src/d1/d1_kernels.c",
    "src/d1/d1_forward.c",
    "src/d1/d1_tok.c",
    "src/api/http_server.c",
    "src/vector/backend.c",
    "layout.c",
    "glue.c",
];

fn main() {
    let c = Path::new("c");
    let mut build = cc::Build::new();
    build
        .std("c17")
        .include(c.join("include"))
        .include(c.join("src/core"))
        .include(c.join("src/artichoke"))
        .include(c.join("src/scheduler"))
        .warnings(true)
        .extra_warnings(true)
        .flag("-Wpedantic")
        .flag("-Wshadow")
        .flag("-Wconversion")
        .flag("-Wstrict-prototypes")
        .flag("-Werror")
        .flag("-pthread");
    for source in SOURCES {
        build.file(c.join(source));
        println!("cargo:rerun-if-changed=c/{source}");
    }
    println!("cargo:rerun-if-changed=c/include/xksm.h");
    println!("cargo:rerun-if-changed=build.rs");
    build.compile("xksm_core");
    println!("cargo:rustc-link-lib=pthread");
    println!("cargo:rustc-link-lib=m");
}
