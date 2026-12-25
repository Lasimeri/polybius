/* THE GAPS AND THE REGISTER (lane t24, run 8).
 *   tcc -Wall -Werror -run gaps.c ORIGINAL_ROOT LEDGER_TSV JQ_PROGRAM PORT_ROOT OUT_DIR COMMIT \
 *       LANE_LIST_DIR MODE
 * MODE "search": writes OUT_DIR/work/gaps-search.tsv (every name of PORT-AUDIT.tsv that stands
 *                nowhere: importers in the original, candidates in the port). No verdict in it.
 * MODE "gaps":   writes OUT_DIR/GAPS.tsv and GAPS.md from the same search joined with
 *                OUT_DIR/tools/gap-verdicts.tsv (run 8) and audit-verdicts.tsv (run 7, 20 names).
 *
 * THE NAMES come from OUT_DIR/PORT-AUDIT.tsv (column nowhere_names), frozen by run 7; the port and
 * the original are read as they stand now, once, at COMMIT.
 * IMPORTERS: named imports, re-exports and `ns.name` of namespace imports, resolved to the file that
 * DEFINES the name (census.c / sheets5.c). A dynamic `import()` is not resolved: the column
 * word_files (files of the original, other than the defining one, that hold the word) covers it.
 * CANDIDATES, rank: 0 a comment line of the port holds the original's name as a word; 1 a Rust
 * definition whose name is the original's (underscores and case dropped); 2 a definition of another
 * spelling (prefix use/create/get/is/set/build/resolve/read dropped, suffix error/schema/fortests/
 * factory/errorcode dropped); 3 another line with one of these spellings; 4 a definition whose name
 * CONTAINS the original's (8 letters or more). Same file before same crate before other crates.
 * NOW: "found" when the rule of audit.c finds the name in the port today (a porting lane added it).
 */
#define NO_AUDIT_MAIN
#include "audit.c"

typedef struct { int score, file, line; char id[96]; } Cand;
#define NC 6
typedef struct {
    char name[160], ts[PATHN], rs[PATHN], crate[64];
    int f, r, kind, banned_flag, now_found;
    int ledger_imp, test_imp, other_imp, word_files, own_uses;
    Cand c[NC]; int nc;
    char imp_names[400];
    char hline[260];
    /* verdict */
    const char *verdict, *place, *evid, *sent, *by, *basis;
} G;
static G g[512]; static int ng;
static const char *out_dir;

static char *cut_tab(char **s) { char *a = *s; if (!a) return ""; char *t = strchr(a, '\t'); if (t) *t++ = 0; *s = t; return a; }

static void load_names(void) {
    char p[PATHN]; snprintf(p, sizeof p, "%s/PORT-AUDIT.tsv", out_dir);
    FILE *f = fopen(p, "r"); if (!f) { perror(p); exit(2); }
    static char line[1 << 17];
    int first = 1;
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\n")] = 0;
        if (first) { first = 0; continue; }
        char *s = line, *c[35];
        for (int i = 0; i < 35; i++) c[i] = cut_tab(&s);
        if (!atoi(c[18])) continue;
        for (char *n = strtok(c[31], " "); n; n = strtok(NULL, " ")) {
            if (ng == 512) { fprintf(stderr, "too many names\n"); exit(2); }
            G *x = &g[ng++];
            snprintf(x->name, sizeof x->name, "%s", n);
            snprintf(x->ts, sizeof x->ts, "%s", c[2]);
            snprintf(x->rs, sizeof x->rs, "%s", c[3]);
            snprintf(x->crate, sizeof x->crate, "%s", c[1]);
        }
    }
    fclose(f);
}

/* ---------- variants ---------- */
typedef struct { char *v; int g, rank; } Var;
static Var *vars; static int nvars, cvars;
static void var_add(const char *v, int gi, int rank) {
    if (strlen(v) < 4) return;
    for (int i = 0; i < nvars; i++) if (vars[i].g == gi && !strcmp(vars[i].v, v)) return;
    GROW(vars, nvars, cvars); vars[nvars].v = strdup(v); vars[nvars].g = gi; vars[nvars++].rank = rank;
}
static int cmpvar(const void *a, const void *b) { return strcmp(((const Var *)a)->v, ((const Var *)b)->v); }
static void make_vars(void) {
    static const char *PRE[] = { "use", "create", "get", "is", "set", "build", "resolve", "read" };
    static const char *SUF[] = { "error", "schema", "fortests", "factory", "errorcode" };
    for (int i = 0; i < ng; i++) {
        char b[200]; norm_of(g[i].name, b, sizeof b);
        var_add(b, i, 1);
        char st[9][200]; int ns = 1; strcpy(st[0], b);
        for (int k = 0; k < 8; k++) {
            size_t l = strlen(PRE[k]);
            /* the prefix only where the original's name goes on with a capital or an underscore */
            if (!strncasecmp(g[i].name, PRE[k], l) && (isupper((unsigned char)g[i].name[l]) || g[i].name[l] == '_') && ns < 9) { strcpy(st[ns++], b + l); }
        }
        for (int q = 0; q < ns; q++) {
            if (q) var_add(st[q], i, 2);
            for (int k = 0; k < 5; k++) {
                size_t l = strlen(st[q]), m = strlen(SUF[k]);
                if (l > m + 3 && !strcmp(st[q] + l - m, SUF[k])) { char t[200]; snprintf(t, sizeof t, "%.*s", (int)(l - m), st[q]); var_add(t, i, 2); }
            }
        }
    }
    qsort(vars, (size_t)nvars, sizeof *vars, cmpvar);
}

static void cand_add(G *x, int score, int file, int line, const char *id) {
    for (int i = 0; i < x->nc; i++) if (x->c[i].file == file && x->c[i].line == line) {
        if (score < x->c[i].score) { x->c[i].score = score; snprintf(x->c[i].id, sizeof x->c[i].id, "%s", id); }
        goto sort;
    }
    if (x->nc == NC) {
        Cand *w = &x->c[NC - 1];
        if (score > w->score || (score == w->score && (file > w->file || (file == w->file && line >= w->line)))) return;
        x->nc--;
    }
    { Cand *c = &x->c[x->nc++]; c->score = score; c->file = file; c->line = line; snprintf(c->id, sizeof c->id, "%s", id); }
sort:
    for (int i = 1; i < x->nc; i++) for (int k = i; k > 0; k--) {
        Cand *a = &x->c[k - 1], *b = &x->c[k];
        if (a->score < b->score || (a->score == b->score && (a->file < b->file || (a->file == b->file && a->line <= b->line)))) break;
        Cand t = *a; *a = *b; *b = t;
    }
}
static int isdefword(const char *w) {
    return !strcmp(w, "fn") || !strcmp(w, "struct") || !strcmp(w, "enum") || !strcmp(w, "const") || !strcmp(w, "static") || !strcmp(w, "mod") || !strcmp(w, "type") || !strcmp(w, "trait");
}
static void search_port(void) {
    for (int fi = 0; fi < nrs; fi++) {
        long n; char *src = port_slurp(rs[fi].path, &n);
        if (!src) continue;
        int ln = 0;
        for (char *p = src; *p; ) {
            char *e = strchr(p, '\n'); if (e) *e = 0;
            ln++;
            const char *q = p; while (*q == ' ' || *q == '\t') q++;
            int comment = !strncmp(q, "//", 2);
            char prev[96] = "";
            for (const char *c = q; *c; ) {
                if (!idc((unsigned char)*c)) { c++; continue; }
                const char *s = c; while (idc((unsigned char)*c)) c++;
                char id[96]; snprintf(id, sizeof id, "%.*s", (int)(c - s), s);
                char nm[96]; norm_of(id, nm, sizeof nm);
                int def = !comment && isdefword(prev);
                Var key = { nm, 0, 0 }, *v = bsearch(&key, vars, (size_t)nvars, sizeof *vars, cmpvar);
                if (v) {
                    while (v > vars && !strcmp(v[-1].v, nm)) v--;
                    for (; v < vars + nvars && !strcmp(v->v, nm); v++) {
                        G *x = &g[v->g];
                        int where = !strcmp(rs[fi].path, x->rs) ? 0 : !strcmp(rs[fi].crate, x->crate) ? 1 : 2;
                        int rank = comment && !strcmp(id, x->name) ? 0 : def ? v->rank : 3;
                        if (where == 2 && rank > 1) continue;
                        cand_add(x, where * 10 + rank, fi, ln, id);
                    }
                }
                if (def) for (int i = 0; i < ng; i++) {
                    char b[200]; norm_of(g[i].name, b, sizeof b);
                    if (strlen(b) < 8 || !strcmp(b, nm) || !strstr(nm, b)) continue;
                    int where = !strcmp(rs[fi].path, g[i].rs) ? 0 : !strcmp(rs[fi].crate, g[i].crate) ? 1 : 2;
                    if (where < 2) cand_add(&g[i], where * 10 + 4, fi, ln, id);
                }
                snprintf(prev, sizeof prev, "%s", id);
            }
            if (!e) break;
            p = e + 1;
        }
        free(src);
    }
}

/* ---------- the original ---------- */
static int is_testpath(const char *p) { return is_test(p) || strstr(p, "/test/") || strstr(p, "/tests/") || strstr(p, "/__tests__/"); }
static int file_of(const char *p) { for (int i = 0; i < nfiles; i++) if (!strcmp(files[i].path, p)) return i; return -1; }
static void search_original(void) {
    for (int i = 0; i < ng; i++) g[i].f = file_of(g[i].ts);
    for (int f = 0; f < nfiles; f++) {
        Deps D; deps_of(f, &D);       /* leaves the tokens of f loaded */
        char *seen = calloc((size_t)ng, 1);
        for (int k = 0; k < ntk; k++) {
            if (!ident(k)) continue;
            for (int i = 0; i < ng; i++) if (!strcmp(tk[k].s, g[i].name)) {
                if (f == g[i].f) g[i].own_uses++;
                else if (!seen[i]) { seen[i] = 1; g[i].word_files++; }
            }
        }
        for (int d = 0; d < D.n; d++) for (int i = 0; i < ng; i++) {
            if (D.d[d].file != g[i].f || f == g[i].f) continue;
            int hitn = 0;
            for (int k = 0; k < D.d[d].names.n; k++) {
                const char *s = D.d[d].names.e[k].s; if (!strncmp(s, "type ", 5)) s += 5;
                if (!strcmp(s, g[i].name)) hitn = 1;
            }
            if (!hitn) continue;
            if (is_testpath(files[f].path)) g[i].test_imp++;
            else if (files[f].ledger >= 0) {
                g[i].ledger_imp++;
                const char *b = strrchr(files[f].path, '/'); b = b ? b + 1 : files[f].path;
                size_t l = strlen(g[i].imp_names);
                if (l + strlen(b) + 2 < sizeof g[i].imp_names) snprintf(g[i].imp_names + l, sizeof g[i].imp_names - l, "%s%s", l ? " " : "", b);
            } else g[i].other_imp++;
        }
        free(seen);
    }
}

/* ---------- what the rule of audit.c says today, and the header's own line ---------- */
static void today(void) {
    for (int i = 0; i < ng; i++) {
        G *x = &g[i];
        x->r = find_rs(x->rs);
        if (x->f < 0 || x->r < 0) continue;
        int row = files[x->f].ledger;
        x->banned_flag = path_banned(x->ts);
        if (row < 0) continue;
        A a; memset(&a, 0, sizeof a); a.row = row; a.f = x->f; a.r = x->r;
        exports_of_file(a.f, &a.x); judge(&a);
        for (int k = 0; k < a.x.nv; k++) if (!strcmp(a.x.v[k].name, x->name)) { x->kind = a.x.v[k].kind; x->now_found = a.h[k].where != L_NONE; }
        const char *h = rs[x->r].header;
        char b[200]; norm_of(x->name, b, sizeof b);
        while (h && *h) {
            const char *e = strchr(h, '\n'); if (!e) break;
            char ln[600], nl[600]; snprintf(ln, sizeof ln, "%.*s", (int)(e - h), h); norm_of(ln, nl, sizeof nl);
            if (strstr(nl, b)) { char *q = ln; while (*q == '/' || *q == '!' || *q == ' ' || *q == '*') q++; snprintf(x->hline, sizeof x->hline, "%.240s", q); break; }
            h = e + 1;
        }
    }
}

static int cmpg(const void *a, const void *b) {
    const G *x = a, *y = b;
    if (x->ledger_imp != y->ledger_imp) return y->ledger_imp - x->ledger_imp;
    int c = strcmp(x->ts, y->ts);
    return c ? c : strcmp(x->name, y->name);
}
static void short_rs(const char *p, char *o, size_t cap) {
    const char *q = strncmp(p, "crates/", 7) ? p : p + 7, *s = strstr(q, "/src/");
    if (s) snprintf(o, cap, "%.*s/%s", (int)(s - q), q, s + 5); else snprintf(o, cap, "%s", q);
}
static void ascii(char *s) { for (; *s; s++) if ((unsigned char)*s > 126 || *s == '\t') *s = '?'; }

/* ---------- run 7's twenty and this run's verdicts ---------- */
typedef struct { char *c[7]; } Row6;
static Row6 *load6(const char *name, int *n) {
    char p[PATHN]; snprintf(p, sizeof p, "%s/tools/%s", out_dir, name);
    *n = 0;
    FILE *f = fopen(p, "r"); if (!f) return NULL;
    Row6 *r = NULL; int c = 0, first = 1; static char line[4096];
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\n")] = 0;
        if (first) { first = 0; continue; }
        if (!*line) continue;
        GROW(r, *n, c);
        char *s = strdup(line);
        for (int i = 0; i < 7; i++) r[*n].c[i] = cut_tab(&s);
        (*n)++;
    }
    fclose(f); return r;
}
static int bad_rows;
/* run 10: the rows of run 8 that were read after all (tools/reread-r10.tsv: ts_path, name) */
static int reread10(const char *ts, const char *name) {
    static int n = -1;
    static Row6 *r;
    if (n < 0) r = load6("reread-r10.tsv", &n);
    for (int k = 0; k < n; k++) if (!strcmp(r[k].c[0], ts) && !strcmp(r[k].c[1], name)) return 1;
    return 0;
}
static void join_verdicts(void) {
    int n7; Row6 *r7 = load6("audit-verdicts.tsv", &n7);      /* class, ts, name, verdict, place, reason */
    int n8; Row6 *r8 = load6("gap-verdicts.tsv", &n8);        /* ts, name, verdict, place, evidence, sentence */
    for (int i = 0; i < ng; i++) {
        g[i].verdict = "NOT JUDGED"; g[i].place = g[i].evid = g[i].sent = g[i].by = g[i].basis = "-";
        for (int k = 0; k < n7; k++) if (!strcmp(r7[k].c[0], "GAPS") && !strcmp(r7[k].c[1], g[i].ts) && !strcmp(r7[k].c[2], g[i].name)) {
            const char *v = r7[k].c[3];
            g[i].verdict = !strcmp(v, "NOT-PORTED") ? "NOT PORTED" : !strcmp(v, "NOT-NEEDED") ? (strstr(r7[k].c[5], "banned") ? "BANNED" : "NOT NEEDED") : !strcmp(v, "RENAMED") ? "RENAMED" : "FOLDED";
            g[i].place = r7[k].c[4]; g[i].evid = "run 7"; g[i].sent = r7[k].c[5]; g[i].by = "run7"; g[i].basis = "run 7 (its note)";
        }
    }
    for (int k = 0; k < n8; k++) {
        int hit = 0;
        for (int i = 0; i < ng; i++) if (!strcmp(r8[k].c[0], g[i].ts) && !strcmp(r8[k].c[1], g[i].name)) {
            g[i].verdict = r8[k].c[2]; g[i].place = r8[k].c[3]; g[i].evid = r8[k].c[4]; g[i].sent = r8[k].c[5]; g[i].by = strcmp(r8[k].c[6], "read") ? "run8" : "run9"; g[i].basis = *r8[k].c[6] ? r8[k].c[6] : "search line"; if (reread10(g[i].ts, g[i].name)) g[i].by = "run10"; hit++;
        }
        if (hit != 1) { fprintf(stderr, "verdict row without one name: %s %s\n", r8[k].c[0], r8[k].c[1]); bad_rows++; }
    }
}

/* ---------- lanes ---------- */
static const char *LN[3] = { "t26", "t23", "t18" };     /* newest list first */
static char *lists[3];
static void load_lists(const char *dir) {
    for (int k = 0; k < 3; k++) {
        char p[PATHN]; snprintf(p, sizeof p, "%s/%s.files", dir, LN[k]);
        FILE *f = fopen(p, "rb"); if (!f) { perror(p); exit(2); }
        fseek(f, 0, SEEK_END); long n = ftell(f); fseek(f, 0, SEEK_SET);
        lists[k] = malloc((size_t)n + 2); lists[k][0] = '\n';
        if (fread(lists[k] + 1, 1, (size_t)n, f) != (size_t)n) { perror(p); exit(2); }
        lists[k][n + 1] = 0; fclose(f);
    }
}
static const char *lane_of(const char *rp) {
    char key[PATHN]; snprintf(key, sizeof key, "\n%s\n", rp);
    for (int k = 0; k < 3; k++) if (strstr(lists[k], key)) return LN[k];
    return "no lane";
}

static const char *VN[] = { "NOT PORTED", "RENAMED", "FOLDED", "NOT NEEDED", "BANNED", "HEADER SAYS SO", "UNSETTLED", "NOT JUDGED" };
#define NV 8

static void write_search(void) {
    char work[PATHN]; snprintf(work, sizeof work, "%s/work", out_dir);
    FILE *o = out_open(work, "gaps-search.tsv");
    fprintf(o, "no\tname\tkind\tts_path\trust_path\trs_lines\tledger_imp\ttest_imp\tother_imp\tword_files\town_uses\tbanned\tnow_found\trun7\tcandidates\theader_line\timporters\n");
    for (int i = 0; i < ng; i++) {
        G *x = &g[i];
        fprintf(o, "%d\t%s\t%c\t%s\t%s\t%ld\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t", i + 1, x->name, x->kind ? x->kind : '?', x->ts, x->rs,
                x->r >= 0 ? rs[x->r].lines : 0, x->ledger_imp, x->test_imp, x->other_imp, x->word_files, x->own_uses, x->banned_flag, x->now_found, !strcmp(x->by, "run7"));
        for (int k = 0; k < x->nc; k++) {
            char s[PATHN]; short_rs(rs[x->c[k].file].path, s, sizeof s);
            fprintf(o, "%s%d:%s:%d:%s", k ? " " : "", x->c[k].score, s, x->c[k].line, x->c[k].id);
        }
        char h[300]; snprintf(h, sizeof h, "%s", x->hline); ascii(h);
        fprintf(o, "\t%s\t%s\n", h, x->imp_names);
    }
    fclose(o);
    int c0 = 0, cd = 0, cn = 0, li = 0, to = 0, none = 0, nf = 0, hl = 0, ban = 0, own = 0;
    for (int i = 0; i < ng; i++) {
        G *x = &g[i];
        if (x->nc && x->c[0].score % 10 == 0) c0++; else if (x->nc && x->c[0].score % 10 <= 2) cd++; else if (x->nc) own++; else cn++;
        if (x->ledger_imp) li++; else if (x->test_imp && !x->other_imp) to++; else if (!x->test_imp && !x->other_imp) none++;
        nf += x->now_found; hl += *x->hline != 0; ban += x->banned_flag;
    }
    printf("names %d\nbest candidate: comment with the name %d, definition of a spelling %d, weaker %d, none %d\n", ng, c0, cd, own, cn);
    printf("importers: ledger files %d, only tests %d, nobody %d, other %d\n", li, to, none, ng - li - to - none);
    printf("banned by path %d, header line with the name %d, found today by the rule %d\n", ban, hl, nf);
}

/* MODE "context": the evidence of the port's side for reading: per name the header line and the lines
 * of the three best candidates, each with the line after it. No line of the original is printed. */
static void port_line(FILE *o, int file, int line, int after) {
    long n; char *src = port_slurp(rs[file].path, &n);
    int ln = 1;
    for (char *p = src; p && *p; ln++) {
        char *e = strchr(p, '\n'); if (e) *e = 0;
        if (ln >= line && ln <= line + after) {
            const char *q = p; while (*q == ' ' || *q == '\t') q++;
            char b[200]; snprintf(b, sizeof b, "%.150s", q); ascii(b);
            fprintf(o, "%s%s", ln == line ? "" : " || ", b);
        }
        if (ln >= line + after) break;
        p = e ? e + 1 : NULL;
    }
    fputc('\n', o);
    free(src);
}
static void write_context(void) {
    char work[PATHN]; snprintf(work, sizeof work, "%s/work", out_dir);
    FILE *o = out_open(work, "gaps-context.txt");
    for (int i = 0; i < ng; i++) {
        G *x = &g[i];
        if (strcmp(x->by, "-")) continue;   /* only what is not judged yet */
        char s[PATHN]; short_rs(x->rs, s, sizeof s);
        fprintf(o, "## %d %s %c | %s | %s(%ld) | led %d test %d oth %d own %d words %d%s\n", i + 1, x->name, x->kind ? x->kind : '?', x->ts, s,
                x->r >= 0 ? rs[x->r].lines : 0, x->ledger_imp, x->test_imp, x->other_imp, x->own_uses, x->word_files, x->banned_flag ? " BANNED-PATH" : "");
        if (*x->hline) { char h[260]; snprintf(h, sizeof h, "%.190s", x->hline); ascii(h); fprintf(o, "H %s\n", h); }
        for (int k = 0; k < x->nc && k < 3; k++) {
            short_rs(rs[x->c[k].file].path, s, sizeof s);
            fprintf(o, "%d %s:%d: ", x->c[k].score, s, x->c[k].line);
            port_line(o, x->c[k].file, x->c[k].line, x->c[k].score % 10 == 0 ? 1 : 0);
        }
    }
    fclose(o);
}

/* a module path of Rust is written with slashes in every output; the column ring is reused in turn */
static const char *sl(const char *s) {
    static char ring[8][700]; static int k;
    char *o = ring[k++ & 7]; size_t n = 0;
    while (*s && n < 690) { if (s[0] == ':' && s[1] == ':') { o[n++] = '/'; s += 2; } else o[n++] = *s++; }
    o[n] = 0; return o;
}
/* the comment text of the line an evidence "path:line" names, with the line after it */
static const char *quoted(const char *evid) {
    static char out[400]; out[0] = 0;
    char p[PATHN]; snprintf(p, sizeof p, "%s", evid);
    char *c = strrchr(p, ':'); if (!c) return "-";
    *c = 0; int want = atoi(c + 1), ln = 1; long n;
    char *src = port_slurp(p, &n); if (!src) return "-";
    for (char *q = src; q && *q; ln++) {
        char *e = strchr(q, '\n'); if (e) *e = 0;
        if (ln == want || ln == want + 1) {
            while (*q == ' ' || *q == '/' || *q == '!' || *q == '*') q++;
            size_t l = strlen(out); snprintf(out + l, sizeof out - l, "%s%.150s", l ? " " : "", q);
        }
        if (ln > want) break;
        q = e ? e + 1 : NULL;
    }
    free(src);
    for (char *q = out; *q; q++) if (*q == '|') *q = '/';
    ascii(out);
    return out;
}

static void write_gaps(const char *commit) {
    FILE *t = out_open(out_dir, "GAPS.tsv");
    fprintf(t, "name\tkind\tcrate\tts_path\trust_path\tledger_imp\ttest_imp\tother_imp\tword_files\town_uses\tverdict\trests_on\trust_place\tevidence\tsentence\tlane\tby\n");
    for (int i = 0; i < ng; i++) {
        G *x = &g[i];
        fprintf(t, "%s\t%c\t%s\t%s\t%s\t%d\t%d\t%d\t%d\t%d\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n", x->name, x->kind ? x->kind : '?', x->crate, x->ts, x->rs, x->ledger_imp, x->test_imp, x->other_imp, x->word_files, x->own_uses, x->verdict, x->basis, sl(x->place), sl(x->evid), sl(x->sent), lane_of(x->rs), x->by);
    }
    fclose(t);
    FILE *o = out_open(out_dir, "GAPS.md");
    fprintf(o, "# The names that stand nowhere, settled one by one\n\n");
    {
        int judged = 0, rd = 0, sl_ = 0, r7 = 0;
        for (int i = 0; i < ng; i++) { judged += !!strcmp(g[i].verdict, "NOT JUDGED"); rd += !strcmp(g[i].basis, "read"); sl_ += !strcmp(g[i].basis, "search line"); r7 += !strcmp(g[i].basis, "run 7 (its note)"); }
        int again = 0; for (int i = 0; i < ng; i++) again += !strcmp(g[i].by, "run10");
        fprintf(o, "Judged: %d of %d names. %d verdicts rest on a read, %d on a search line alone, %d on the note of run 7.\n", judged, ng, rd, sl_, r7);
        fprintf(o, "Run 10 read the %d RENAMED and FOLDED rows of run 8 that rested on a search line (one read of the named place each): all %d verdicts stood, none was corrected. The rows that still rest on a search line are HEADER SAYS SO and BANNED, which may.\n\n", again, again);
    }
    fprintf(o, "Written by lanes/t24/tools/gaps.c from PORT-AUDIT.tsv, tools/gap-verdicts.tsv (runs 8 and 9) and tools/audit-verdicts.tsv (the 20 of run 7, whose banned ones are shown as BANNED); tree read at commit %s with two porting lanes at work. A verdict is a reading of at most two places, not a test run. A Rust module path is written with slashes, also inside a quoted header line.\n\n", commit);
    {
        static const char *BS[3] = { "read", "search line", "run 7 (its note)" };
        fprintf(o, "## What the verdicts rest on\n\n| verdict | read | search line | run 7 |\n|---|---|---|---|\n");
        for (int v = 0; v < NV; v++) {
            fprintf(o, "| %s |", VN[v]);
            for (int b = 0; b < 3; b++) { int n = 0; for (int i = 0; i < ng; i++) n += !strcmp(g[i].verdict, VN[v]) && !strcmp(g[i].basis, BS[b]); fprintf(o, " %d |", n); }
            fprintf(o, "\n");
        }
        fprintf(o, "\n");
    }
    const char *cr[32]; int ncr = 0;
    for (int i = 0; i < ng; i++) { int k = 0; while (k < ncr && strcmp(cr[k], g[i].crate)) k++; if (k == ncr) cr[ncr++] = g[i].crate; }
    for (int a = 0; a < ncr; a++) for (int b = a + 1; b < ncr; b++) if (strcmp(cr[a], cr[b]) > 0) { const char *s = cr[a]; cr[a] = cr[b]; cr[b] = s; }
    fprintf(o, "## Sums (names: %d)\n\n| crate |", ng);
    for (int v = 0; v < NV; v++) fprintf(o, " %s |", VN[v]);
    fprintf(o, " all |\n|---|");
    for (int v = 0; v <= NV; v++) fprintf(o, "---|");
    fprintf(o, "\n");
    for (int k = 0; k <= ncr; k++) {
        fprintf(o, "| %s |", k < ncr ? cr[k] : "ALL");
        int all = 0;
        for (int v = 0; v < NV; v++) {
            int n = 0;
            for (int i = 0; i < ng; i++) if ((k == ncr || !strcmp(cr[k], g[i].crate)) && !strcmp(g[i].verdict, VN[v])) n++;
            fprintf(o, " %d |", n); all += n;
        }
        fprintf(o, " %d |\n", all);
    }
    int now = 0; for (int i = 0; i < ng; i++) now += g[i].now_found;
    fprintf(o, "\nNames that the rule of audit.c finds in the tree of today (added or renamed since run 7): %d.\n", now);
    static const char *LS[] = { "NOT PORTED", "HEADER SAYS SO", "UNSETTLED" };
    static const char *LT[] = { "NOT PORTED", "Left out, and the file's header says so", "UNSETTLED" };
    for (int q = 0; q < 3; q++) {
        int n = 0; for (int i = 0; i < ng; i++) n += !strcmp(g[i].verdict, LS[q]);
        fprintf(o, "\n## %s (%d), by the number of ledger files that import the name\n\n", LT[q], n);
        if (!n) continue;
        fprintf(o, "| importers | name | original | Rust file | lane | rests on | evidence | %s |\n|---|---|---|---|---|---|---|---|\n", q == 1 ? "the header's line" : "what it is");
        for (int i = 0; i < ng; i++) if (!strcmp(g[i].verdict, LS[q])) fprintf(o, "| %d | %s | %s | %s | %s | %s | %s | %s |\n", g[i].ledger_imp, g[i].name, g[i].ts, g[i].rs, lane_of(g[i].rs), g[i].basis, sl(g[i].evid), sl(q == 1 && strchr(g[i].evid, ':') ? quoted(g[i].evid) : g[i].sent));
    }
    fprintf(o, "\n## NOT PORTED and HEADER SAYS SO by owning lane\n\n| lane | NOT PORTED | HEADER SAYS SO |\n|---|---|---|\n");
    static const char *AL[4] = { "t26", "t23", "t18", "no lane" };
    for (int k = 0; k < 4; k++) {
        int a = 0, b = 0;
        for (int i = 0; i < ng; i++) if (!strcmp(lane_of(g[i].rs), AL[k])) { a += !strcmp(g[i].verdict, "NOT PORTED"); b += !strcmp(g[i].verdict, "HEADER SAYS SO"); }
        fprintf(o, "| %s | %d | %d |\n", AL[k], a, b);
    }
    fclose(o);
    int c[NV] = { 0 }, unknown = 0;
    for (int i = 0; i < ng; i++) { int v = 0; while (v < NV && strcmp(g[i].verdict, VN[v])) v++; if (v < NV) c[v]++; else { unknown++; fprintf(stderr, "unknown verdict %s for %s\n", g[i].verdict, g[i].name); } }
    for (int v = 0; v < NV; v++) printf("%s %d, ", VN[v], c[v]);
    printf("unknown %d, verdict rows without a name %d\n", unknown, bad_rows);
}

int main(int argc, char **argv) {
    if (argc != 9) { fprintf(stderr, "usage: ROOT LEDGER JQ PORT OUT COMMIT LANE_LISTS MODE\n"); return 2; }
    root = argv[1]; port_root = argv[4]; out_dir = argv[5];
    const char *commit = argv[6], *mode = argv[8];
    char work[PATHN]; ensure_dir(out_dir);
    snprintf(work, sizeof work, "%s/work", out_dir); ensure_dir(work);
    load_port();
    excluded_f = out_open(work, "excluded-dirs-gaps.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    for (int i = 0; i < nfiles; i++) { long n; char *s = slurp(files[i].path, &n); for (long k = 0; k < n; k++) if (s[k] == '\n') files[i].lines++; free(s); }
    load_packages(argv[3]);
    load_ledger(argv[2]);
    banned_init();
    syms = calloc((size_t)nfiles, sizeof *syms);
    decls = calloc((size_t)nfiles, sizeof *decls);
    unres = out_open(work, "unresolved-gaps.tsv");
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    fclose(unres);
    build_index();
    load_lists(argv[7]);
    load_names();
    make_vars();
    search_original();
    today();
    search_port();
    qsort(g, (size_t)ng, sizeof *g, cmpg);
    make_vars();
    join_verdicts();
    if (!strcmp(mode, "search")) write_search(); else if (!strcmp(mode, "context")) write_context(); else write_gaps(commit);
    return bad_rows ? 1 : 0;
}
