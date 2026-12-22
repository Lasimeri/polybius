//! The C interface of the XKS-Memory core (`c/include/xksm.h`), as far as this crate uses it,
//! and the glue of this crate (`c/glue.c`, the `xksm_rs_*` functions). Every struct is
//! `#[repr(C)]` and matches the C definition field for field; the generated test in
//! `layout.rs` compares sizes and offsets with what the C compiler says. C enums are `int`.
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
/// The file system failed, or the store cannot be used; `xksm_errmsg` says how.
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
/// N-gram recall over bigrams, trigrams, quadgrams and the infini-gram index.
pub const XKSM_NGRAM_MODE_FULL: c_int = 1;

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
    pub sha3_512: [u8; 64],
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
    pub as_of_us: i64,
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
    pub after_us: i64,
    pub before_us: i64,
    pub recency_half_life_days: f64,
    pub as_of_us: i64,
    pub budget_us: u64,
}

/// One hit of a search by words and meaning.
#[repr(C)]
#[derive(Clone, Copy)]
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

/// How an n-gram recall is run.
#[repr(C)]
pub struct xksm_ngram_opts {
    pub mode: c_int,
    pub ns: *const c_char,
    pub session: *const c_char,
    pub cwd: *const c_char,
    pub limit: usize,
    pub recency_days: f64,
    pub bidirectional: c_int,
}

/// One hit of an n-gram recall.
#[repr(C)]
pub struct xksm_ngram_hit {
    pub id: i64,
    pub score: f64,
    pub raw_ngram_score: f64,
    pub freshness: f64,
    pub compat: f64,
    pub bi_hits: u32,
    pub tri_hits: u32,
    pub quad_hits: u32,
    pub infini_hits: u32,
    pub infini_max_len: u32,
    pub infini_occ: u32,
    pub per_tok_embeds: u32,
}

/// The hits of an n-gram recall (`xksm_ngram_free`).
#[repr(C)]
pub struct xksm_ngram_result {
    pub hits: *mut xksm_ngram_hit,
    pub count: usize,
    pub query_tokens: u64,
    pub per_tok_embeds_recalled: u64,
    pub total_bi_hits: u64,
    pub total_tri_hits: u64,
    pub total_quad_hits: u64,
    pub total_infini_hits: u64,
    pub max_infini_len: u32,
    pub tail_infini_hits: u64,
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

/// The memories of one namespace (`xksm_ns_counts_free`).
#[repr(C)]
pub struct xksm_ns_count {
    pub ns: *mut c_char,
    pub memories: i64,
    pub embedded: i64,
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

/// The user's configuration (`~/.config/xks-memory/config.ini`, else the defaults).
#[repr(C)]
pub struct xksm_config {
    pub turn_recall_min: c_int,
    pub turn_recall_max: c_int,
    pub turn_recall_k: c_int,
    pub turn_recall_budget: c_int,
    pub turn_recall_floor: f64,
    pub turn_recall_cooldown: c_int,
    pub mmr_max_cos: f64,
    pub recency_days: f64,
    pub cross_harness: [c_char; 16],
    pub recall_code: c_int,
    pub threads: c_int,
    pub embed_threads: c_int,
    pub cache_percent: c_int,
    pub auto_rebuild_threshold: c_int,
    pub github_repo: [c_char; 256],
    pub backup_schedule: [c_char; 32],
    pub cache_mb: c_int,
    pub l3_buffer_mb: c_int,
    pub ngram_residency: [c_char; 16],
}

unsafe extern "C" {
    pub fn xksm_open(path: *const c_char, out: *mut *mut xksm) -> xksm_status;
    pub fn xksm_close(db: *mut xksm);
    pub fn xksm_errmsg(db: *const xksm) -> *const c_char;
    pub fn xksm_schema_version(db: *const xksm) -> c_int;
    pub fn xksm_version() -> *const c_char;
    pub fn xksm_simd_name() -> *const c_char;
    pub fn xksm_config_load(cfg: *mut xksm_config) -> xksm_status;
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
    pub fn xksm_search_free(result: *mut xksm_search_result);
    pub fn xksm_hybrid_free(result: *mut xksm_hybrid_result);
    pub fn xksm_ngram_recall(
        db: *mut xksm,
        text: *const c_char,
        opts: *const xksm_ngram_opts,
        out: *mut xksm_ngram_result,
    ) -> xksm_status;
    pub fn xksm_ngram_free(result: *mut xksm_ngram_result);
    pub fn xksm_semantic_build(
        db: *mut xksm,
        opts: *const c_void,
        report: *mut xksm_semantic_report,
    ) -> xksm_status;
    pub fn xksm_semantic_update(db: *mut xksm, embedded: *mut usize) -> xksm_status;
    pub fn xksm_semantic_built_memories(db: *mut xksm) -> usize;
    pub fn xksm_semantic_dim(db: *mut xksm) -> usize;
    pub fn xksm_vector_rebuild_quant(db: *mut xksm) -> xksm_status;
    pub fn xksm_lex_rebuild(db: *mut xksm) -> xksm_status;
    pub fn xksm_ns_counts(
        db: *mut xksm,
        model: *const c_char,
        out: *mut *mut xksm_ns_count,
        count: *mut usize,
    ) -> xksm_status;
    pub fn xksm_ns_counts_free(list: *mut xksm_ns_count, count: usize);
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
        value: *mut c_void,
        cap: usize,
        len: *mut usize,
    ) -> xksm_status;
    pub fn xksm_kv_put(
        db: *mut xksm,
        key: *const c_char,
        value: *const c_void,
        len: usize,
    ) -> xksm_status;
    pub fn xksm_kv_add(db: *mut xksm, key: *const c_char, delta: i64, out: *mut i64)
    -> xksm_status;
    pub fn xksm_kv_delete(db: *mut xksm, key: *const c_char) -> xksm_status;
    pub fn xksm_telemetry_record_recall(
        db: *mut xksm,
        recall_us: u64,
        verbal_hits: u64,
        code_hits: u64,
        mmr_drops: u64,
        gate_drops: u64,
        chars_injected: u64,
    );
    pub fn xksm_telemetry_record_kv_cache(db: *mut xksm, prefix_preserved: u64, delta_skips: u64);
    #[allow(clippy::too_many_arguments)]
    pub fn xksm_telemetry_update_build(
        db: *mut xksm,
        state: u32,
        phase: u32,
        trigger: u32,
        done: u64,
        total: u64,
        started_us: i64,
        last_ms: u64,
        rate_ops_s: u64,
        rate_kib_s: u64,
    );

    // The glue of this crate (`c/glue.c`).
    pub fn xksm_rs_store_dir(db: *mut xksm) -> *const c_char;
    pub fn xksm_rs_vec_get(db: *mut xksm, id: i64, out: *mut f32, dim: usize) -> c_int;
    pub fn xksm_rs_recall_nosnip(
        db: *mut xksm,
        query: *const c_char,
        opts: *const xksm_hybrid_opts,
        out: *mut xksm_hybrid_result,
    ) -> xksm_status;
    pub fn xksm_rs_search_nosnip(
        db: *mut xksm,
        query: *const c_char,
        opts: *const xksm_search_opts,
        out: *mut xksm_search_result,
    ) -> xksm_status;
    pub fn xksm_rs_cache_set_context(db: *mut xksm, text: *const c_char, len: usize, turn: u64);
    pub fn xksm_rs_maintain_probe(db: *mut xksm, out: *mut u64);
    pub fn xksm_rs_infini_build(db: *mut xksm) -> xksm_status;
    pub fn xksm_rs_telemetry_counters(db: *mut xksm, out: *mut u64);
    #[allow(clippy::too_many_arguments)]
    pub fn xksm_rs_record_hook(
        db: *mut xksm,
        harness: *const c_char,
        event: *const c_char,
        session: *const c_char,
        query: *const c_char,
        ctx: *const c_char,
        ctx_len: usize,
        shown: u32,
        latency_us: u32,
        phase: u32,
        timestamp_us: i64,
        pre: *const u64,
    );
    pub fn xksm_rs_sha256(data: *const c_void, n: usize, out: *mut u8);
    #[allow(clippy::too_many_arguments)]
    pub fn xksm_rs_estimate_budget(
        db: *mut xksm,
        query: *const c_char,
        top_id: i64,
        top_cos: f64,
        no_env_d1: c_int,
        tier: *mut u32,
        tokens: *mut u32,
        reuse: *mut i64,
    ) -> c_int;
    pub fn xksm_rs_compress(
        db: *mut xksm,
        query: *const c_char,
        body: *const c_char,
        len: usize,
        ratio: f64,
        out_len: *mut usize,
    ) -> *mut c_char;
    pub fn xksm_rs_free(pointer: *mut c_void);
    /// Of `c/layout.c`: the structure sizes and field offsets, for the layout test.
    pub fn xksm_rs_layout(out: *mut usize, cap: usize) -> usize;
}
