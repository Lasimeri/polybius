//! The structure sizes and field offsets of `ffi`, in the order `c/layout.c` reports them.
//! GENERATED from one list together with `c/layout.c`: a binding that drifts from `xksm.h`
//! fails the test.

use std::mem::{offset_of, size_of};

use crate::ffi;

fn rust_layout() -> Vec<usize> {
    vec![
        size_of::<ffi::xksm_memory>(),
        offset_of!(ffi::xksm_memory, id),
        offset_of!(ffi::xksm_memory, ns),
        offset_of!(ffi::xksm_memory, category),
        offset_of!(ffi::xksm_memory, state),
        offset_of!(ffi::xksm_memory, text),
        offset_of!(ffi::xksm_memory, text_len),
        offset_of!(ffi::xksm_memory, created_us),
        offset_of!(ffi::xksm_memory, modified_us),
        offset_of!(ffi::xksm_memory, event_us),
        offset_of!(ffi::xksm_memory, importance),
        offset_of!(ffi::xksm_memory, pinned),
        offset_of!(ffi::xksm_memory, source_id),
        offset_of!(ffi::xksm_memory, checksum),
        size_of::<ffi::xksm_import_opts>(),
        offset_of!(ffi::xksm_import_opts, ns),
        offset_of!(ffi::xksm_import_opts, category),
        offset_of!(ffi::xksm_import_opts, format),
        offset_of!(ffi::xksm_import_opts, chunk_target),
        offset_of!(ffi::xksm_import_opts, event_us),
        offset_of!(ffi::xksm_import_opts, header),
        size_of::<ffi::xksm_import_result>(),
        offset_of!(ffi::xksm_import_result, source_id),
        offset_of!(ffi::xksm_import_result, chunks),
        offset_of!(ffi::xksm_import_result, added),
        offset_of!(ffi::xksm_import_result, duplicates),
        size_of::<ffi::xksm_search_opts>(),
        offset_of!(ffi::xksm_search_opts, ns),
        offset_of!(ffi::xksm_search_opts, categories),
        offset_of!(ffi::xksm_search_opts, match_),
        offset_of!(ffi::xksm_search_opts, limit),
        size_of::<ffi::xksm_search_hit>(),
        offset_of!(ffi::xksm_search_hit, id),
        offset_of!(ffi::xksm_search_hit, score),
        offset_of!(ffi::xksm_search_hit, snippet),
        size_of::<ffi::xksm_search_result>(),
        offset_of!(ffi::xksm_search_result, hits),
        offset_of!(ffi::xksm_search_result, count),
        size_of::<ffi::xksm_hybrid_opts>(),
        offset_of!(ffi::xksm_hybrid_opts, ns),
        offset_of!(ffi::xksm_hybrid_opts, categories),
        offset_of!(ffi::xksm_hybrid_opts, match_),
        offset_of!(ffi::xksm_hybrid_opts, limit),
        offset_of!(ffi::xksm_hybrid_opts, depth),
        offset_of!(ffi::xksm_hybrid_opts, k),
        offset_of!(ffi::xksm_hybrid_opts, w_lexical),
        offset_of!(ffi::xksm_hybrid_opts, w_vector),
        size_of::<ffi::xksm_hybrid_hit>(),
        offset_of!(ffi::xksm_hybrid_hit, id),
        offset_of!(ffi::xksm_hybrid_hit, score),
        offset_of!(ffi::xksm_hybrid_hit, lexical_rank),
        offset_of!(ffi::xksm_hybrid_hit, vector_rank),
        offset_of!(ffi::xksm_hybrid_hit, lexical_score),
        offset_of!(ffi::xksm_hybrid_hit, vector_score),
        offset_of!(ffi::xksm_hybrid_hit, snippet),
        size_of::<ffi::xksm_hybrid_result>(),
        offset_of!(ffi::xksm_hybrid_result, hits),
        offset_of!(ffi::xksm_hybrid_result, count),
        size_of::<ffi::xksm_session_info>(),
        offset_of!(ffi::xksm_session_info, harness),
        offset_of!(ffi::xksm_session_info, id),
        offset_of!(ffi::xksm_session_info, cwd),
        offset_of!(ffi::xksm_session_info, first_us),
        offset_of!(ffi::xksm_session_info, last_us),
        offset_of!(ffi::xksm_session_info, turns),
        size_of::<ffi::xksm_cache_info>(),
        offset_of!(ffi::xksm_cache_info, records),
        offset_of!(ffi::xksm_cache_info, capacity),
        offset_of!(ffi::xksm_cache_info, resident),
        offset_of!(ffi::xksm_cache_info, hits),
        offset_of!(ffi::xksm_cache_info, misses),
        offset_of!(ffi::xksm_cache_info, evictions),
        offset_of!(ffi::xksm_cache_info, bytes),
        offset_of!(ffi::xksm_cache_info, byte_limit),
        offset_of!(ffi::xksm_cache_info, percent),
        size_of::<ffi::xksm_semantic_report>(),
        offset_of!(ffi::xksm_semantic_report, memories),
        offset_of!(ffi::xksm_semantic_report, embedded),
        offset_of!(ffi::xksm_semantic_report, tokens),
        offset_of!(ffi::xksm_semantic_report, vocab),
        offset_of!(ffi::xksm_semantic_report, pairs),
        offset_of!(ffi::xksm_semantic_report, nnz),
        offset_of!(ffi::xksm_semantic_report, t_tokens),
        offset_of!(ffi::xksm_semantic_report, t_cooc),
        offset_of!(ffi::xksm_semantic_report, t_ppmi),
        offset_of!(ffi::xksm_semantic_report, t_svd),
        offset_of!(ffi::xksm_semantic_report, t_embed),
        offset_of!(ffi::xksm_semantic_report, t_store),
        offset_of!(ffi::xksm_semantic_report, t_total),
        offset_of!(ffi::xksm_semantic_report, gpu_used),
        offset_of!(ffi::xksm_semantic_report, device),
    ]
}

#[test]
fn the_bindings_have_the_layout_the_c_compiler_gives_the_structures() {
    let rust = rust_layout();
    let mut c = vec![0usize; rust.len() + 8];
    // SAFETY: `c` is valid for `c.len()` writes, and the function writes at most that many.
    let count = unsafe { ffi::xksm_rs_layout(c.as_mut_ptr(), c.len()) };
    assert_eq!(
        count,
        rust.len(),
        "the two generated lists have the same length"
    );
    assert_eq!(&c[..count], &rust[..]);
}
