//! The C interface of the XKS-Memory core (`c/include/xksm.h`), as far as this crate uses it.
//! Every struct is `#[repr(C)]` and matches the C definition field for field; the generated
//! test in `layout.rs` compares sizes and offsets with what the C compiler says. C enums are
//! `int`.
#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

/// The status of a call.
pub type xksm_status = c_int;
/// Success.
pub const XKSM_OK: xksm_status = 0;
/// A bad argument.
pub const XKSM_EINVAL: xksm_status = 1;
/// An allocation failed.
pub const XKSM_ENOMEM: xksm_status = 2;
/// SQLite or the file system failed; `xksm_errmsg` says how.
pub const XKSM_EIO: xksm_status = 3;
/// The store's schema is newer than this library.
pub const XKSM_ESCHEMA: xksm_status = 4;
/// Nothing of that name.
pub const XKSM_ENOTFOUND: xksm_status = 5;
/// An identical memory or source is already stored.
pub const XKSM_EXISTS: xksm_status = 6;
/// Stored bytes do not hash to their recorded SHA-256.
pub const XKSM_ECORRUPT: xksm_status = 7;

/// The category of a remembered event.
pub const XKSM_CAT_EPISODIC: c_int = 1;
/// Plain text input.
pub const XKSM_FMT_TEXT: c_int = 1;
/// "No time" in optional time fields.
pub const XKSM_TIME_NONE: i64 = i64::MIN;

/// An open store (opaque).
#[repr(C)]
pub struct xksm {
    _private: [u8; 0],
}

/// A stored memory; its strings belong to the record (`xksm_memory_free`).
#[repr(C)]
pub struct xksm_memory {
    pub id: i64,
    pub ns: *mut c_char,
    pub category: c_int,
    pub state: c_int,
    pub text: *mut c_char,
    pub text_len: usize,
    pub created_us: i64,
    pub modified_us: i64,
    pub event_us: i64,
    pub importance: f64,
    pub pinned: c_int,
    pub source_id: i64,
    pub checksum: [u8; 32],
}

/// How a buffer is imported.
#[repr(C)]
pub struct xksm_import_opts {
    pub ns: *const c_char,
    pub category: c_int,
    pub format: c_int,
    pub chunk_target: usize,
    pub event_us: i64,
    pub header: *const c_char,
}

/// What an import did.
#[repr(C)]
pub struct xksm_import_result {
    pub source_id: i64,
    pub chunks: usize,
    pub added: usize,
    pub duplicates: usize,
}

/// How a word search is run.
#[repr(C)]
pub struct xksm_search_opts {
    pub ns: *const c_char,
    pub categories: u32,
    pub match_: c_int,
    pub limit: usize,
}

/// One hit of a word search.
#[repr(C)]
pub struct xksm_search_hit {
    pub id: i64,
    pub score: f64,
    pub snippet: *mut c_char,
}

/// The hits of a word search (`xksm_search_free`).
#[repr(C)]
pub struct xksm_search_result {
    pub hits: *mut xksm_search_hit,
    pub count: usize,
}

/// How a search by words and meaning is run.
#[repr(C)]
pub struct xksm_hybrid_opts {
    pub ns: *const c_char,
    pub categories: u32,
    pub match_: c_int,
    pub limit: usize,
    pub depth: usize,
    pub k: f64,
    pub w_lexical: f64,
    pub w_vector: f64,
}

/// One hit of a search by words and meaning.
#[repr(C)]
pub struct xksm_hybrid_hit {
    pub id: i64,
    pub score: f64,
    pub lexical_rank: usize,
    pub vector_rank: usize,
    pub lexical_score: f64,
    pub vector_score: f64,
    pub snippet: *mut c_char,
}

/// The hits of a search by words and meaning (`xksm_hybrid_free`).
#[repr(C)]
pub struct xksm_hybrid_result {
    pub hits: *mut xksm_hybrid_hit,
    pub count: usize,
}

/// One recorded session (`xksm_session_list_free`).
#[repr(C)]
pub struct xksm_session_info {
    pub harness: *mut c_char,
    pub id: *mut c_char,
    pub cwd: *mut c_char,
    pub first_us: i64,
    pub last_us: i64,
    pub turns: i64,
}

/// The state of the record cache.
#[repr(C)]
pub struct xksm_cache_info {
    pub records: i64,
    pub capacity: u32,
    pub resident: u32,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub bytes: usize,
    pub byte_limit: usize,
    pub percent: c_int,
}

/// What a build of the word-vector table did.
#[repr(C)]
pub struct xksm_semantic_report {
    pub memories: usize,
    pub embedded: usize,
    pub tokens: usize,
    pub vocab: usize,
    pub pairs: u64,
    pub nnz: u64,
    pub t_tokens: f64,
    pub t_cooc: f64,
    pub t_ppmi: f64,
    pub t_svd: f64,
    pub t_embed: f64,
    pub t_store: f64,
    pub t_total: f64,
    pub gpu_used: c_int,
    pub device: [c_char; 64],
}

unsafe extern "C" {
    pub fn xksm_open(path: *const c_char, out: *mut *mut xksm) -> xksm_status;
    pub fn xksm_close(db: *mut xksm);
    pub fn xksm_errmsg(db: *const xksm) -> *const c_char;
    pub fn xksm_schema_version(db: *const xksm) -> c_int;
    pub fn xksm_version() -> *const c_char;
    pub fn xksm_memory_get(db: *mut xksm, id: i64, out: *mut xksm_memory) -> xksm_status;
    pub fn xksm_memory_free(memory: *mut xksm_memory);
    pub fn xksm_memory_count(db: *mut xksm, ns: *const c_char) -> i64;
    pub fn xksm_source_info(
        db: *mut xksm,
        source: i64,
        uri: *mut c_char,
        cap: usize,
        imported_us: *mut i64,
    ) -> xksm_status;
    pub fn xksm_import_buffer(
        db: *mut xksm,
        uri: *const c_char,
        data: *const c_void,
        len: usize,
        opts: *const xksm_import_opts,
        result: *mut xksm_import_result,
    ) -> xksm_status;
    pub fn xksm_search(
        db: *mut xksm,
        query: *const c_char,
        opts: *const xksm_search_opts,
        out: *mut xksm_search_result,
    ) -> xksm_status;
    pub fn xksm_search_free(result: *mut xksm_search_result);
    pub fn xksm_semantic_recall(
        db: *mut xksm,
        text: *const c_char,
        expand: *const c_void,
        opts: *const xksm_hybrid_opts,
        out: *mut xksm_hybrid_result,
    ) -> xksm_status;
    pub fn xksm_hybrid_free(result: *mut xksm_hybrid_result);
    pub fn xksm_semantic_build(
        db: *mut xksm,
        opts: *const c_void,
        report: *mut xksm_semantic_report,
    ) -> xksm_status;
    pub fn xksm_semantic_update(db: *mut xksm, embedded: *mut usize) -> xksm_status;
    pub fn xksm_semantic_built_memories(db: *mut xksm) -> usize;
    pub fn xksm_semantic_dim(db: *mut xksm) -> usize;
    pub fn xksm_cache_stats(db: *const xksm, out: *mut xksm_cache_info);
    pub fn xksm_session_touch(
        db: *mut xksm,
        harness: *const c_char,
        id: *const c_char,
        cwd: *const c_char,
        event_us: i64,
    ) -> xksm_status;
    pub fn xksm_session_list(
        db: *mut xksm,
        harness: *const c_char,
        limit: usize,
        out: *mut *mut xksm_session_info,
        count: *mut usize,
    ) -> xksm_status;
    pub fn xksm_session_list_free(list: *mut xksm_session_info, count: usize);
    pub fn xksm_mirror_turn(db: *mut xksm, root: *const c_char, source: i64) -> xksm_status;
    pub fn xksm_kv_get(
        db: *mut xksm,
        key: *const c_char,
        value: *mut u8,
        cap: usize,
        len: *mut usize,
    ) -> xksm_status;
    pub fn xksm_kv_put(
        db: *mut xksm,
        key: *const c_char,
        value: *const u8,
        len: usize,
    ) -> xksm_status;
    pub fn xksm_kv_delete(db: *mut xksm, key: *const c_char) -> xksm_status;
    /// Of `c/layout.c`: the structure sizes and field offsets, for the layout test.
    pub fn xksm_rs_layout(out: *mut usize, cap: usize) -> usize;
}
