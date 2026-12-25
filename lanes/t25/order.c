/* Deliverables 2 and 3: the directories of packages/services/src, what each
 * imports, their kind, the order of their layers, and proposed ledger rows.
 *   tcc -Wall -Werror -run order.c ROOT PKG_JQ LEDGER_TSV REPO SERVICE_USE SERVICE_NEED OUT_DIR
 * Writes into OUT_DIR:
 *   service-order.tsv            one row per node
 *   service-order-files.tsv      one row per non-test file
 *   service-edges.tsv            one row per (node, node) import, with its file counts
 *   service-external.tsv         one row per (node, what kind, name)
 *   proposed-rows-services.tsv   13 ledger columns plus svc_layer, svc_kind, vendor_text_lines
 *
 * NODE: a directory of packages/services/src; every file that stands directly in
 * src is a node of its own, "(root)/NAME" (rule: node.ts and index.ts import every
 * directory and would otherwise weld the files beside them into one group).
 * IMPORTS: by name through re-exporting files (census_lib.h); type imports count.
 * A file that re-exports from another node imports it too.
 *
 * KIND, assigned by rule, first that holds:
 *   BANNED   more than half of the node's lines are in files banned by path
 *   ACCOUNT  the node's name, or files holding half of its lines, match ACC_RE
 *   GLUE     at least GLUE_MIN of its code lines are glue lines: an import of a
 *            packages/rpc module, or a line naming a channel or proxy call (GLUE_RE)
 *   FEATURE  otherwise */
#include "census_lib.h"

static void rec_call(int from, const char *spec, char kind, int t) { (void)from; (void)spec; (void)kind; (void)t; }

#define SRC "packages/services/src/"
#define GLUE_MIN 0.15
#define ACC_RE "oauth|billing|subscription|coding-?plan|credential|account|login|payment|entitlement|bigmodel|zhipu|(^|[^a-z])z-?ai($|[^a-z])"
#define GLUE_RE "ProxyChannel|IChannel|IServerChannel|toService|fromService|registerChannel|getChannel|channel\\.(call|listen)|\\.call<|\\.listen<|createServiceDescriptor|ServiceChannels\\."
#define RPC_RE "from \"(@zcode/rpc|[./]*(\\.\\./)*rpc/)"

#define MN 256
typedef struct {
    char name[128];
    long files, lines, banf, banl, wordf, wordl, hitf, hitl, code, glue, ledf;
    long ported, skel, stays, pmiss;     /* distinct ledger files imported */
    int screens, layer, group, gsize;
    char areas[512], cl_areas[512];
    const char *kind;
} Node;
static Node nd[MN]; static int nn;
static long adj[MN][MN], adjv[MN][MN];  /* importing files: all, and value imports */
typedef struct { int n; char what[16], name[160]; long files; int last; } Ext;
static Ext *ex; static int nex, cex;
static int *fnode; static long *flines; static int *fhits;
static regex_t re_acc, re_glue, re_rpc;
static const char *repo;

static int node_id(const char *name) {
    for (int i = 0; i < nn; i++) if (!strcmp(nd[i].name, name)) return i;
    if (nn == MN) { fprintf(stderr, "too many nodes\n"); exit(2); }
    snprintf(nd[nn].name, 128, "%s", name);
    return nn++;
}

static void ext_add(int n, const char *what, const char *name, int file) {
    for (int i = 0; i < nex; i++)
        if (ex[i].n == n && !strcmp(ex[i].what, what) && !strcmp(ex[i].name, name)) {
            if (ex[i].last != file) { ex[i].files++; ex[i].last = file; }
            return;
        }
    GROW(ex, nex, cex);
    Ext *e = &ex[nex++];
    e->n = n; e->files = 1; e->last = file;
    snprintf(e->what, sizeof e->what, "%s", what);
    snprintf(e->name, sizeof e->name, "%s", name);
}

static const char *ledger_state(int t) {
    const Row *r = &rows[files[t].ledger];
    if (!strcmp(r->f[1], "JS") && !*r->f[12]) return "STAYS-JS";
    char full[PATHN * 2];
    snprintf(full, sizeof full, "%s/%s", repo, r->f[12]);
    FILE *f = fopen(full, "r");
    if (!f) return "LEDGER-MISSING-FILE";
    static char a[4096];
    size_t n = fread(a, 1, sizeof a - 1, f);
    a[n] = 0;
    fclose(f);
    char *nl = strchr(a, '\n');
    if (nl && nl[1]) return "PORTED";
    if (nl) *nl = 0;
    return starts(a, "//! Port of") && ends(a, "Not yet ported.") ? "SKELETON" : "PORTED";
}

/* one import of file f (in node n) that lands on file t */
static void lands(int f, int t, int type) {
    int n = fnode[f];
    if (t < 0) return;
    if (fnode[t] >= 0) {
        int m = fnode[t];
        if (m != n) {
            static unsigned char *seen; static unsigned char *seenv; static int last = -1;
            if (!seen) { seen = calloc(MN, 1); seenv = calloc(MN, 1); }
            if (last != f) { memset(seen, 0, MN); memset(seenv, 0, MN); last = f; }
            if (!seen[m]) { adj[n][m]++; seen[m] = 1; }
            if (!type && !seenv[m]) { adjv[n][m]++; seenv[m] = 1; }
        }
    }
    if (files[t].ledger >= 0) {
        ext_add(n, ledger_state(t), files[t].path, f);
    } else if (fnode[t] < 0) {
        char pk[PATHN];
        package_of(files[t].path, pk);
        ext_add(n, "NO-ROW", *pk ? pk : files[t].path, f);
    }
}

/* the whole module t: itself and what it passes on */
static void lands_whole(int f, int t, int type, int depth) {
    if (t < 0 || depth > 12) return;
    lands(f, t, type);
    for (int k = 0; k < syms[t].nx; k++) if (syms[t].x[k].target >= 0) lands_whole(f, syms[t].x[k].target, type || syms[t].x[k].type, depth + 1);
}

static int builtin(const char *s) {
    static const char *B[] = { "assert", "async_hooks", "buffer", "child_process", "cluster", "crypto", "dns", "events", "fs", "http", "http2", "https", "module", "net", "os", "path", "perf_hooks", "process", "querystring", "readline", "stream", "string_decoder", "timers", "tls", "tty", "url", "util", "vm", "worker_threads", "zlib", "dgram", "console", "constants" };
    if (starts(s, "node:")) return 1;
    size_t n = strcspn(s, "/");
    for (size_t i = 0; i < sizeof B / sizeof *B; i++) if (strlen(B[i]) == n && !strncmp(s, B[i], n)) return 1;
    return 0;
}

/* specifiers that no file of the tree answers: builtins, npm, unresolved */
static void externals(int f) {
    char *src = slurp(files[f].path, NULL);
    lex(src);
    free(src);
    for (int i = 0; i < ntk; i++) {
        if (tk[i].t != 's') continue;
        int spec = is(i - 1, "from") || is(i - 1, "import") || (is(i - 1, "(") && (is(i - 2, "import") || is(i - 2, "require")));
        const char *s = tk[i].s;
        if (!spec || !*s || *s == '.' || *s == '#' || starts(s, "@/") || strchr(s, ' ')) continue;
        int found = 0;
        for (int k = 0; k < files[f].nout; k++) if (!strcmp(edges[files[f].out[k]].spec, s)) { found = 1; break; }
        if (found) continue;
        char name[160];
        size_t n = strcspn(s, "/");
        if (*s == '@' && s[n]) n += 1 + strcspn(s + n + 1, "/");
        snprintf(name, sizeof name, "%.*s", (int)n, s);
        if (builtin(s)) ext_add(fnode[f], "BUILTIN", starts(name, "node:") ? name + 5 : name, f);
        else if (starts(s, "@zcode/")) ext_add(fnode[f], "UNRESOLVED", s, f);
        else ext_add(fnode[f], "NPM", name, f);
    }
}

/* code lines (not blank, not wholly comment) and glue lines of a file */
static void glue_count(int f, long *code, long *glue) {
    char *src = slurp(files[f].path, NULL);
    int in = 0;
    for (char *p = src; *p;) {
        char *e = strchr(p, '\n');
        if (e) *e = 0;
        char *t = p;
        while (*t == ' ' || *t == '\t') t++;
        int comment = 0;
        if (in) { comment = 1; if (strstr(t, "*/")) in = 0; }
        else if (starts(t, "//")) comment = 1;
        else if (starts(t, "/*")) { comment = 1; if (!strstr(t + 2, "*/")) in = 1; }
        if (*t && !comment) {
            (*code)++;
            if (!regexec(&re_glue, t, 0, NULL, 0) || !regexec(&re_rpc, t, 0, NULL, 0)) (*glue)++;
        }
        if (!e) break;
        p = e + 1;
    }
    free(src);
}

/* ---- groups (Tarjan) and layers ---- */
static int idx[MN], low[MN], onst[MN], st[MN], sp, counter, ngroups;
static void tarjan(int v, long a[MN][MN]) {
    idx[v] = low[v] = ++counter; st[sp++] = v; onst[v] = 1;
    for (int w = 0; w < nn; w++) {
        if (!a[v][w]) continue;
        if (!idx[w]) { tarjan(w, a); if (low[w] < low[v]) low[v] = low[w]; }
        else if (onst[w] && idx[w] < low[v]) low[v] = idx[w];
    }
    if (low[v] == idx[v]) {
        int w, size = 0, first = sp;
        do { w = st[--first]; size++; } while (w != v);
        for (int i = first; i < sp; i++) { nd[st[i]].group = ngroups; nd[st[i]].gsize = size; onst[st[i]] = 0; }
        sp = first; ngroups++;
    }
}
/* groups come out of Tarjan with every group a node needs before the node's own */
static void layering(long a[MN][MN]) {
    memset(idx, 0, sizeof idx);
    sp = counter = ngroups = 0;
    for (int v = 0; v < nn; v++) if (!idx[v]) tarjan(v, a);
    static int gl[MN];
    for (int g = 0; g < ngroups; g++) {
        gl[g] = 0;
        for (int v = 0; v < nn; v++) if (nd[v].group == g)
            for (int w = 0; w < nn; w++) if (a[v][w] && nd[w].group != g && gl[nd[w].group] + 1 > gl[g]) gl[g] = gl[nd[w].group] + 1;
    }
    for (int v = 0; v < nn; v++) nd[v].layer = gl[nd[v].group];
}

static void word_add(char *list, size_t cap, const char *w) {
    char pat[80], hay[520];
    snprintf(pat, sizeof pat, ",%s,", w);
    snprintf(hay, sizeof hay, ",%s,", list);
    if (strstr(hay, pat)) return;
    size_t n = strlen(list);
    snprintf(list + n, cap - n, "%s%s", n ? "," : "", w);
}

static void names_of(FILE *o, int v, const char *what) {
    int any = 0;
    for (int i = 0; i < nex; i++) if (ex[i].n == v && !strcmp(ex[i].what, what)) { fprintf(o, "%s%s", any ? "," : "", ex[i].name); any = 1; }
    if (!any) fputc('-', o);
}

static int split(char *s, char **c, int max) {
    s[strcspn(s, "\n")] = 0;
    int n = 0;
    while (s && n < max) { c[n++] = s; s = strchr(s, '\t'); if (s) *s++ = 0; }
    return n;
}

static int cmpnode(const void *a, const void *b) {
    const Node *x = &nd[*(const int *)a], *y = &nd[*(const int *)b];
    if (x->layer != y->layer) return x->layer - y->layer;
    if (x->group != y->group) return x->group - y->group;
    return strcmp(x->name, y->name);
}

int main(int argc, char **argv) {
    if (argc != 8) { fprintf(stderr, "usage: ROOT PKG_JQ LEDGER REPO USE NEED OUT_DIR\n"); return 2; }
    root = argv[1];
    repo = argv[4];
    const char *out = argv[7];
    excluded_f = out_open(out, "needs-excluded.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    load_packages(argv[2]);
    load_ledger(argv[3]);
    banned_init();
    if (regcomp(&re_acc, ACC_RE, REG_EXTENDED | REG_ICASE | REG_NOSUB) || regcomp(&re_glue, GLUE_RE, REG_EXTENDED | REG_NOSUB) || regcomp(&re_rpc, RPC_RE, REG_EXTENDED | REG_NOSUB)) return 2;
    syms = calloc((size_t)nfiles, sizeof *syms);
    unres = out_open(out, "needs-unres.tsv");
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    fclose(unres);

    fnode = malloc(sizeof *fnode * (size_t)nfiles);
    flines = calloc((size_t)nfiles, sizeof *flines);
    fhits = calloc((size_t)nfiles, sizeof *fhits);
    long not_source = 0;
    for (int f = 0; f < nfiles; f++) {
        fnode[f] = -1;
        const char *p = files[f].path;
        if (!starts(p, SRC)) continue;
        if (strcmp(kind_of(p), "source")) { not_source++; continue; }
        const char *r = p + strlen(SRC), *s = strchr(r, '/');
        char name[128];
        if (s) snprintf(name, sizeof name, "%.*s", (int)(s - r), r);
        else snprintf(name, sizeof name, "(root)/%s", r);
        fnode[f] = node_id(name);
    }
    for (int f = 0; f < nfiles; f++) {
        int n = fnode[f];
        if (n < 0) continue;
        Node *d = &nd[n];
        long len;
        char *src = slurp(files[f].path, &len);
        for (long i = 0; i < len; i++) flines[f] += src[i] == '\n';
        free(src);
        char list[128];
        fhits[f] = text_hits(files[f].path, list, sizeof list);
        d->files++; d->lines += flines[f];
        if (path_banned(files[f].path)) { d->banf++; d->banl += flines[f]; }
        if (!regexec(&re_acc, files[f].path + strlen(SRC), 0, NULL, 0)) { d->wordf++; d->wordl += flines[f]; }
        if (fhits[f]) { d->hitf++; d->hitl += fhits[f]; }
        if (files[f].ledger >= 0) d->ledf++;
        glue_count(f, &d->code, &d->glue);
        for (int k = 0; k < syms[f].ni; k++) {
            Imp *m = &syms[f].i[k];
            if (!strcmp(m->name, "*")) { lands_whole(f, m->target, m->type, 0); continue; }
            if (!*m->name) { lands(f, m->target, m->type); continue; }
            int hops[64], nh = 0;
            Found r;
            if (!find_name(m->target, m->name, 0, hops, &nh, &r)) { lands(f, m->target, m->type); continue; }
            if (r.whole) lands_whole(f, r.file, m->type || r.type, 0);
            else lands(f, r.file, m->type || r.type);
        }
        for (int k = 0; k < syms[f].nx; k++) if (syms[f].x[k].target >= 0) lands(f, syms[f].x[k].target, syms[f].x[k].type);
        externals(f);
    }
    for (int i = 0; i < nex; i++) {
        Node *d = &nd[ex[i].n];
        if (!strcmp(ex[i].what, "PORTED")) d->ported++;
        if (!strcmp(ex[i].what, "SKELETON")) d->skel++;
        if (!strcmp(ex[i].what, "STAYS-JS")) d->stays++;
        if (!strcmp(ex[i].what, "LEDGER-MISSING-FILE")) d->pmiss++;
    }

    /* who waits: screen files that name a service of the node, and their areas */
    static char line[65536], sdir[128][2][96];
    int ns = 0;
    FILE *g = fopen(argv[6], "r");
    if (!g) { perror(argv[6]); return 2; }
    for (int first = 1; fgets(line, sizeof line, g); first = 0) {
        char *c[10];
        if (first || split(line, c, 10) < 10 || ns == 128) continue;
        snprintf(sdir[ns][0], 96, "%s", c[0]);
        snprintf(sdir[ns][1], 96, "%s", c[1]);
        for (int v = 0; v < nn; v++) if (!strcmp(nd[v].name, c[1])) {
            char tmp[512];
            snprintf(tmp, sizeof tmp, "%s", c[9]);
            for (char *a = strtok(tmp, ","); a; a = strtok(NULL, ",")) word_add(nd[v].cl_areas, sizeof nd[v].cl_areas, a);
        }
        ns++;
    }
    fclose(g);
    g = fopen(argv[5], "r");
    if (!g) { perror(argv[5]); return 2; }
    static char seenf[4096][200]; static int seenv[4096]; int nseen = 0;
    for (int first = 1; fgets(line, sizeof line, g); first = 0) {
        char *c[6];
        if (first || split(line, c, 6) < 4 || strcmp(c[1], "SCREEN")) continue;
        for (int s = 0; s < ns; s++) if (!strcmp(sdir[s][0], c[3]))
            for (int v = 0; v < nn; v++) if (!strcmp(nd[v].name, sdir[s][1])) {
                int k;
                for (k = 0; k < nseen; k++) if (seenv[k] == v && !strcmp(seenf[k], c[2])) break;
                if (k == nseen && nseen < 4096) { seenv[nseen] = v; snprintf(seenf[nseen++], 200, "%s", c[2]); nd[v].screens++; }
                word_add(nd[v].areas, sizeof nd[v].areas, c[0]);
            }
    }
    fclose(g);

    for (int v = 0; v < nn; v++) {
        Node *d = &nd[v];
        d->kind = 2 * d->banl > d->lines ? "BANNED"
            : (!regexec(&re_acc, d->name, 0, NULL, 0) || 2 * d->wordl >= d->lines) ? "ACCOUNT"
            : (d->code && (double)d->glue / (double)d->code >= GLUE_MIN) ? "GLUE" : "FEATURE";
    }

    /* the order by value imports only, for comparison; then the order by all */
    static int vlayer[MN], vsize[MN];
    layering(adjv);
    for (int v = 0; v < nn; v++) { vlayer[v] = nd[v].layer; vsize[v] = nd[v].gsize; }
    layering(adj);
    static int order[MN];
    for (int v = 0; v < nn; v++) order[v] = v;
    qsort(order, (size_t)nn, sizeof *order, cmpnode);

    FILE *o = out_open(out, "service-order.tsv");
    fprintf(o, "layer\tgroup\tgroup_size\tnode\tkind\tfiles\tlines\tbanned_files\tbanned_lines\taccount_word_files\tvendor_text_files\tvendor_text_lines\tglue_lines\tcode_lines\tledger_files\tscreen_files\tscreen_areas\tclosure_areas\tvalue_layer\tvalue_group_size\timports_nodes\tledger_ported\tledger_skeleton\tledger_stays_js\tother_packages_no_row\tnpm\tbuiltins\tunresolved\n");
    for (int i = 0; i < nn; i++) {
        int v = order[i];
        Node *d = &nd[v];
        fprintf(o, "%d\tG%d\t%d\t%s\t%s\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\t%d\t%s\t%s\t%d\t%d\t", d->layer, d->group, d->gsize, d->name, d->kind, d->files, d->lines, d->banf, d->banl, d->wordf, d->hitf, d->hitl, d->glue, d->code, d->ledf, d->screens, *d->areas ? d->areas : "-", *d->cl_areas ? d->cl_areas : "-", vlayer[v], vsize[v]);
        int any = 0;
        for (int w = 0; w < nn; w++) if (adj[v][w]) { fprintf(o, "%s%s", any ? "," : "", nd[w].name); any = 1; }
        fprintf(o, "%s\t", any ? "" : "-");
        names_of(o, v, "PORTED"); fputc('\t', o);
        names_of(o, v, "SKELETON"); fputc('\t', o);
        names_of(o, v, "STAYS-JS"); fputc('\t', o);
        names_of(o, v, "NO-ROW"); fputc('\t', o);
        names_of(o, v, "NPM"); fputc('\t', o);
        names_of(o, v, "BUILTIN"); fputc('\t', o);
        names_of(o, v, "UNRESOLVED"); fputc('\n', o);
    }
    fclose(o);
    o = out_open(out, "service-edges.tsv");
    fprintf(o, "from\tto\tfiles\tvalue_files\n");
    for (int v = 0; v < nn; v++) for (int w = 0; w < nn; w++) if (adj[v][w]) fprintf(o, "%s\t%s\t%ld\t%ld\n", nd[v].name, nd[w].name, adj[v][w], adjv[v][w]);
    fclose(o);
    o = out_open(out, "service-external.tsv");
    fprintf(o, "node\twhat\tname\tfiles\n");
    for (int i = 0; i < nex; i++) fprintf(o, "%s\t%s\t%s\t%ld\n", nd[ex[i].n].name, ex[i].what, ex[i].name, ex[i].files);
    fclose(o);

    /* deliverable 3, and the check of the path convention against the ledger */
    int same = 0, differ = 0;
    for (int i = 0; i < nrows; i++) {
        if (!starts(rows[i].f[11], SRC)) continue;
        char r[PATHN];
        rust_path(rows[i].f[11], "zc-services", r);
        if (!strcmp(r, rows[i].f[12])) same++;
        else { differ++; printf("convention differs\t%s\t%s\t%s\n", rows[i].f[11], rows[i].f[12], r); }
    }
    FILE *fo = out_open(out, "service-order-files.tsv");
    fprintf(fo, "node\tfile\tlines\tbanned\tin_ledger\tvendor_text_lines\n");
    o = out_open(out, "proposed-rows-services.tsv");
    fprintf(o, "id\tclass\tflags\tcrate\tlines\tscc\tscc_size\tlayer\twave\tlane\tstatus\tts_path\trust_path\tsvc_layer\tsvc_kind\tvendor_text_lines\n");
    static char (*rp)[256]; static const char **tsp;
    rp = malloc(256 * (size_t)nfiles);
    tsp = malloc(sizeof *tsp * (size_t)nfiles);
    int np = 0, coll = 0, held = 0, skipped_ban = 0, skipped_led = 0;
    long plines = 0;
    for (int i = 0; i < nn; i++) for (int f = 0; f < nfiles; f++) {
        int v = order[i];
        if (fnode[f] != v) continue;
        int ban = path_banned(files[f].path);
        fprintf(fo, "%s\t%s\t%ld\t%d\t%d\t%d\n", nd[v].name, files[f].path, flines[f], ban, files[f].ledger >= 0, fhits[f]);
        if (files[f].ledger >= 0) { skipped_led++; continue; }
        /* a file of a BANNED node that is not itself banned by path keeps its row,
         * with the node's kind beside it */
        if (ban) { skipped_ban++; continue; }
        char r[PATHN];
        rust_path(files[f].path, "zc-services", r);
        for (int k = 0; k < np; k++) if (!strcmp(rp[k], r)) { coll++; printf("collision\t%s\t%s\t%s\n", r, tsp[k], files[f].path); }
        for (int k = 0; k < nrows; k++) if (!strcmp(rows[k].f[12], r)) { held++; printf("held by ledger\t%s\t%s\t%s\n", r, rows[k].f[11], files[f].path); }
        snprintf(rp[np], 256, "%s", r); tsp[np] = files[f].path; np++;
        plines += flines[f];
        fprintf(o, "?\tPORT\t\tzc-services\t%ld\t?\t?\t?\t?\t\ttodo\t%s\t%s\t%d\t%s\t%d\n", flines[f], files[f].path, r, nd[v].layer, nd[v].kind, fhits[f]);
    }
    fclose(o);
    fclose(fo);

    long tf = 0, tl = 0;
    for (int v = 0; v < nn; v++) { tf += nd[v].files; tl += nd[v].lines; }
    printf("nodes %d, files %ld, lines %ld, non-source files left out %ld, groups %d\n", nn, tf, tl, not_source, ngroups);
    printf("proposed rows %d (%ld lines); left out: in the ledger %d, banned %d; path collisions %d; rust paths the ledger holds %d; ledger rows of services reproduced %d, differing %d\n", np, plines, skipped_led, skipped_ban, coll, held, same, differ);
    return 0;
}
