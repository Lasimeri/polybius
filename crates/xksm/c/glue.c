/* glue.c: entry points for the Rust harness of this crate. Not part of XKS-Memory.
 *
 * The harness logic of the project's command line tool (cli/harness.c) reaches into the
 * core's private state (the artichoke handle, the record cache context, the no-snippet recall) and
 * fills large structures (xksm_telemetry, xksm_hook_event, xksm_budget_result,
 * xksm_compress_result) that the Rust side does not mirror. These functions give the Rust side
 * exactly those operations, with the same calls the tool makes, behind small signatures. */
#define _POSIX_C_SOURCE 200809L
#include "artichoke.h"
#include "internal.h"
#include "sha256.h"

#include <stdlib.h>
#include <string.h>

const char *xksm_rs_store_dir(xksm *x);
int xksm_rs_vec_get(xksm *x, int64_t id, float *out, size_t dim);
xksm_status xksm_rs_recall_nosnip(xksm *x, const char *query, const xksm_hybrid_opts *opts,
                                  xksm_hybrid_result *out);
xksm_status xksm_rs_search_nosnip(xksm *x, const char *query, const xksm_search_opts *opts,
                                  xksm_search_result *out);
void xksm_rs_cache_set_context(xksm *x, const char *text, size_t len, uint64_t turn);
void xksm_rs_maintain_probe(xksm *x, uint64_t out[9]);
xksm_status xksm_rs_infini_build(xksm *x);
void xksm_rs_telemetry_counters(xksm *x, uint64_t out[11]);
void xksm_rs_record_hook(xksm *x, const char *harness, const char *event, const char *session,
                         const char *query, const char *ctx, size_t ctx_len, uint32_t shown,
                         uint32_t latency_us, uint32_t phase, int64_t timestamp_us,
                         const uint64_t pre[11]);
void xksm_rs_sha256(const void *data, size_t n, uint8_t out[32]);
int xksm_rs_estimate_budget(xksm *x, const char *query, int64_t top_id, double top_cos,
                            int no_env_d1, uint32_t *tier, uint32_t *tokens, int64_t *reuse);
char *xksm_rs_compress(xksm *x, const char *query, const char *body, size_t len, double ratio,
                       size_t *out_len);
void xksm_rs_free(void *p);

/* The directory of the open store (art_path), or NULL. */
const char *xksm_rs_store_dir(xksm *x) { return x && x->art ? art_path(x->art) : NULL; }

/* The unit vector of a memory: 1 when it was read into out[0..dim). */
int xksm_rs_vec_get(xksm *x, int64_t id, float *out, size_t dim)
{
    return x && x->art && art_vec_get_f32(x->art, id, out, dim) == XKSM_OK;
}

xksm_status xksm_rs_recall_nosnip(xksm *x, const char *query, const xksm_hybrid_opts *opts,
                                  xksm_hybrid_result *out)
{
    return xksm__semantic_recall_nosnip(x, query, NULL, opts, out);
}

xksm_status xksm_rs_search_nosnip(xksm *x, const char *query, const xksm_search_opts *opts,
                                  xksm_search_result *out)
{
    return xksm__search_internal(x, query, opts, 0, out);
}

void xksm_rs_cache_set_context(xksm *x, const char *text, size_t len, uint64_t turn)
{
    xksm__cache_set_context(x, text, len, turn);
}

/* What maintain() of the tool reads: lex_tail_slots, lex_indexed_slots, memories_slots,
 * vec_count, infini present (0/1), infini tokens, infini documents, infini indexed slots,
 * quant_ready. */
void xksm_rs_maintain_probe(xksm *x, uint64_t out[9])
{
    memset(out, 0, 9 * sizeof *out);
    if (!x || !x->art)
        return;
    xksm_engine_info ei;
    memset(&ei, 0, sizeof ei);
    (void)xksm_engine_stats(x, &ei);
    out[0] = ei.lex_tail_slots;
    out[1] = ei.lex_indexed_slots;
    out[2] = ei.memories_slots;
    out[3] = ei.vec_count;
    uint64_t toks = 0, docs = 0;
    int has = art_infini_has(x->art, &toks, &docs);
    out[4] = has ? 1u : 0u;
    out[5] = toks;
    out[6] = docs;
    out[7] = has ? art_infini_indexed_slots(x->art) : 0u;
    xksm_telemetry tm;
    memset(&tm, 0, sizeof tm);
    (void)xksm_telemetry_get(x, &tm);
    out[8] = tm.quant_ready;
}

xksm_status xksm_rs_infini_build(xksm *x)
{
    return x && x->art ? art_infini_build(x->art) : XKSM_EINVAL;
}

/* The telemetry counters record_hook_telemetry() of the tool takes differences of. */
void xksm_rs_telemetry_counters(xksm *x, uint64_t out[11])
{
    xksm_telemetry t;
    memset(&t, 0, sizeof t);
    (void)xksm_telemetry_get(x, &t);
    out[0] = t.ngram_word_hits;
    out[1] = t.ngram_bigram_hits;
    out[2] = t.ngram_oov_hits;
    out[3] = t.pteca_tri_hits;
    out[4] = t.pteca_quad_hits;
    out[5] = t.pteca_infini_hits;
    out[6] = t.infini_max_match_len;
    out[7] = t.pteca_per_tok_embeds_injected;
    out[8] = t.pteca_per_tok_embeds_recalled;
    out[9] = t.pteca_kv_delta_skips;
    out[10] = t.last_scan_mode;
}

static uint32_t delta32(uint64_t post, uint64_t pre) { return post >= pre ? (uint32_t)(post - pre) : 0u; }

/* record_hook_telemetry() of the tool without its ledger line (the Rust side writes that). */
void xksm_rs_record_hook(xksm *x, const char *harness, const char *event, const char *session,
                         const char *query, const char *ctx, size_t ctx_len, uint32_t shown,
                         uint32_t latency_us, uint32_t phase, int64_t timestamp_us,
                         const uint64_t pre[11])
{
    if (!x)
        return;
    uint64_t post[11];
    xksm_rs_telemetry_counters(x, post);
    xksm_hook_event he;
    memset(&he, 0, sizeof he);
    he.timestamp_us = timestamp_us;
    he.latency_us = latency_us;
    he.memories_injected = shown;
    he.chars_injected = ctx && ctx_len ? (uint32_t)ctx_len : 0u;
    he.block_len = he.chars_injected;
    he.block_tokens = (he.block_len + 3u) / 4u;
    he.phase = phase;
    if (ctx && ctx_len)
        xksm__sha256(ctx, ctx_len, he.block_sha256);
    if (pre) {
        he.ngram_hits = delta32(post[0], pre[0]);
        he.bigram_hits = delta32(post[1], pre[1]);
        he.oov_hits = delta32(post[2], pre[2]);
        he.trigram_hits = delta32(post[3], pre[3]);
        he.quadgram_hits = delta32(post[4], pre[4]);
        he.infini_hits = delta32(post[5], pre[5]);
        he.infini_max_len = (uint32_t)post[6];
        he.per_tok_injected = delta32(post[7], pre[7]);
        he.per_tok_recalled = delta32(post[8], pre[8]);
        he.kv_delta_skips = delta32(post[9], pre[9]);
    }
    he.scan_mode = (uint32_t)post[10];
    size_t n = strlen(harness ? harness : "unknown");
    n = n < sizeof he.harness - 1u ? n : sizeof he.harness - 1u;
    memcpy(he.harness, harness ? harness : "unknown", n);
    n = strlen(event ? event : "hook");
    n = n < sizeof he.event - 1u ? n : sizeof he.event - 1u;
    memcpy(he.event, event ? event : "hook", n);
    if (session) {
        n = strlen(session);
        n = n < sizeof he.session - 1u ? n : sizeof he.session - 1u;
        memcpy(he.session, session, n);
    }
    if (query && *query) {
        size_t qc = xksm__utf8_cut(query, strlen(query), sizeof he.query - 1u);
        memcpy(he.query, query, qc);
    }
    if (ctx && ctx_len) {
        size_t pc = xksm__utf8_cut(ctx, ctx_len, sizeof he.payload - 1u);
        memcpy(he.payload, ctx, pc);
        he.payload_len = (uint32_t)pc;
    }
    (void)xksm_hook_event_record(x, &he);
}

void xksm_rs_sha256(const void *data, size_t n, uint8_t out[32]) { xksm__sha256(data, n, out); }

/* The reasoning-budget estimate of a context call (skip_recall with the top hit as hint).
 * 1 when it succeeded. */
int xksm_rs_estimate_budget(xksm *x, const char *query, int64_t top_id, double top_cos,
                            int no_env_d1, uint32_t *tier, uint32_t *tokens, int64_t *reuse)
{
    xksm_budget_opts bo;
    memset(&bo, 0, sizeof bo);
    bo.skip_recall = 1;
    bo.no_env_d1 = no_env_d1;
    bo.hint_reuse_id = top_id;
    bo.hint_reuse_cos = top_cos;
    xksm_budget_result br;
    memset(&br, 0, sizeof br);
    if (xksm_estimate_budget(x, query, &bo, &br) != XKSM_OK)
        return 0;
    *tier = (uint32_t)br.tier;
    *tokens = br.token_budget;
    *reuse = br.reuse_mem_id;
    return 1;
}

/* The compressed form of an excerpt (xksm_compress_context with target_ratio), as a copy the
 * caller frees with xksm_rs_free, or NULL when the core gives nothing shorter. */
char *xksm_rs_compress(xksm *x, const char *query, const char *body, size_t len, double ratio,
                       size_t *out_len)
{
    xksm_compress_opts co;
    memset(&co, 0, sizeof co);
    co.target_ratio = ratio;
    xksm_compress_result cr;
    memset(&cr, 0, sizeof cr);
    char *copy = NULL;
    *out_len = 0;
    if (xksm_compress_context(x, query, body, len, &co, &cr) == XKSM_OK && cr.text &&
        cr.text_len > 0 && cr.text_len < len) {
        copy = malloc(cr.text_len + 1u);
        if (copy) {
            memcpy(copy, cr.text, cr.text_len);
            copy[cr.text_len] = 0;
            *out_len = cr.text_len;
        }
    }
    xksm_compress_free(&cr);
    return copy;
}

void xksm_rs_free(void *p) { free(p); }
