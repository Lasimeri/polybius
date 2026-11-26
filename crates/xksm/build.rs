//! Compiles the vendored C core of XKS-Memory (`c/`, see `c/SOURCE.md`) into this crate and links
//! it to the SQLite that `libsqlite3-sys` bundles. The flags are the ones the project's own build
//! uses: C17 without extensions, its warning set, warnings as errors.

use std::path::Path;

/// The sources of the core library, as `CMakeLists.txt` of XKS-Memory lists them, and the layout
/// reporter of this crate.
const SOURCES: &[&str] = &[
    "src/core/xksm.c",
    "src/core/kv.c",
    "src/core/session.c",
    "src/core/mirror.c",
    "src/core/verify.c",
    "src/core/sha256.c",
    "src/storage/schema.c",
    "src/memory/memory.c",
    "src/cache/cache.c",
    "src/ingest/import.c",
    "src/ingest/structured.c",
    "src/vector/kernels.c",
    "src/vector/search.c",
    "src/core/pool.c",
    "src/retrieval/lexical.c",
    "src/vector/store.c",
    "src/retrieval/hybrid.c",
    "src/semantic/linalg.c",
    "src/semantic/sparse.c",
    "src/semantic/rsvd.c",
    "src/semantic/semantic.c",
    "src/semantic/port.c",
    "src/vector/backend.c",
    "layout.c",
];

fn main() {
    let c = Path::new("c");
    let mut build = cc::Build::new();
    build
        .std("c17")
        .include(c.join("include"))
        .include(c.join("src/core"))
        .warnings(true)
        .extra_warnings(true)
        .flag("-Wpedantic")
        .flag("-Wshadow")
        .flag("-Wconversion")
        .flag("-Wstrict-prototypes")
        .flag("-Werror")
        .flag("-pthread");
    // The header directory of the bundled SQLite, published by libsqlite3-sys (links = "sqlite3").
    if let Ok(include) = std::env::var("DEP_SQLITE3_INCLUDE") {
        build.include(include);
    }
    for source in SOURCES {
        build.file(c.join(source));
        println!("cargo:rerun-if-changed=c/{source}");
    }
    println!("cargo:rerun-if-changed=c/include/xksm.h");
    println!("cargo:rerun-if-changed=build.rs");
    build.compile("xksm_core");
    println!("cargo:rustc-link-lib=m");
}
