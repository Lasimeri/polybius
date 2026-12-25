/* Run 4, deliverables 1 and 2: the import graph of the ledger files of crate
 * zc-services, file by file.
 *   tcc -Wall -Werror -run files.c ROOT PKG_JQ LEDGER_TSV SERVICE_ORDER_FILES SERVICE_ORDER OUT_DIR
 * Writes into OUT_DIR:
 *   service-files.tsv         one row per file
 *   proposed-scc-layer.tsv    ledger columns 6, 7, 8: proposed beside held
 *   service-file-edges.tsv    one row per edge (from, to)
 *   service-file-components.tsv  files and closing edges of components > 1
 *   service-file-outside.tsv  per file: imports that are no edge, by where they lead
 *   service-file-dirs.tsv     per directory: spread of the file layers
 *   service-file-sample.tsv   10 edges, every (n/10)th in path order
 *   service-files-section.md  the section "File by file"
 *   needs-unres.tsv needs-excluded.tsv  (scratch of census_lib.h)
 * NODES: rows of the ledger whose column 4 is zc-services.
 * EDGES: imports and re-exports of each other, resolved by name through
 * re-exporting files to the defining file (census_lib.h). value = some import of
 * the pair is neither an "import type" nor a name declared as type/interface;
 * an import("x").Name in a type position counts as type. */
#include "census_lib.h"

static void rec_call(int from, const char *spec, char kind, int t) { (void)from; (void)spec; (void)kind; (void)t; }

#ifndef MX
#define MX 600
#endif
#define CRATE "zc-services"
static int nn, fileof[MX], rowof[MX];
static int *node_of;                        /* file index -> node, or -1 */
static long ln[MX];

typedef struct { int from, to, value, line, lineval, whole, reexp; char name[120], vname[120]; } FE;
static FE *fe; static int nfe, cfe;
static int em[MX][MX];                      /* edge index + 1 */

typedef struct { int ledger_other, norow, npm, builtin, unres, noname; } Out;
static Out outc[MX];
static char *seenfile;                      /* [node][file] already counted outside */
static long n_resolved_items, n_unres_spec, n_unfound_names, n_dyn_type, n_dyn;
static int out_type;   /* is the import that outside() is being told about a type import */

/* ---- line of the statement that imports `name` from the spec leading to target ---- */
static int word_in(const char *line, const char *w) {
    size_t n = strlen(w);
    for (const char *s = line; n && (s = strstr(s, w)); s++) {
        int a = s == line || !(isalnum((unsigned char)s[-1]) || s[-1] == '_' || s[-1] == '$');
        int b = !(isalnum((unsigned char)s[n]) || s[n] == '_' || s[n] == '$');
        if (a && b) return 1;
    }
    return 0;
}

static int line_of(int f, int target, const char *name) {
    static char **L; static int nl, cl; static char *buf; static int last = -1;
    if (last != f) {
        free(buf);
        buf = slurp(files[f].path, NULL);
        nl = 0;
        for (char *s = buf; s;) {
            GROW(L, nl, cl);
            L[nl++] = s;
            char *e = strchr(s, '\n');
            if (e) *e++ = 0;
            s = e;
        }
        last = f;
    }
    int fallback = 0;
    for (int k = 0; k < files[f].nout; k++) {
        Edge *e = &edges[files[f].out[k]];
        if (e->to != target) continue;
        char a[PATHN], b[PATHN];
        snprintf(a, sizeof a, "\"%s\"", e->spec);
        snprintf(b, sizeof b, "'%s'", e->spec);
        for (int i = 0; i < nl; i++) {
            if (!strstr(L[i], a) && !strstr(L[i], b)) continue;
            if (!fallback) fallback = i + 1;
            if (!*name || *name == '(') return i + 1;
            for (int j = i; j >= 0; j--) {
                if (word_in(L[j], name)) return j + 1;
                const char *t = L[j];
                while (*t == ' ') t++;
                if (starts(t, "import") || starts(t, "export")) break;
            }
        }
    }
    return fallback;
}

/* a tool that includes this file may count the targets outside the graph itself */
#ifdef OWN_OUTSIDE
static void outside(int n, int t);
#else
static void outside(int n, int t) {
    if (seenfile[(size_t)n * (size_t)nfiles + (size_t)t]) return;
    seenfile[(size_t)n * (size_t)nfiles + (size_t)t] = 1;
    if (files[t].ledger >= 0) outc[n].ledger_other++;
    else outc[n].norow++;
}
#endif

/* one import item of node n: target file t, imported name, type or value */
static void lands(int n, int t, const char *name, int type, int spec_target, const char *local, int whole, int reexp) {
    if (t < 0) return;
    n_resolved_items++;
    int m = node_of[t];
    if (m < 0) { out_type = type; outside(n, t); return; }
    if (m == n) return;
    if (!em[n][m]) {
        GROW(fe, nfe, cfe);
        memset(&fe[nfe], 0, sizeof *fe);
        fe[nfe].from = n; fe[nfe].to = m;
        em[n][m] = ++nfe;
    }
    FE *e = &fe[em[n][m] - 1];
    int line = line_of(fileof[n], spec_target, local);
    if (!*e->name) { snprintf(e->name, sizeof e->name, "%s", name); e->line = line; e->whole = whole; e->reexp = reexp; }
    if (!type && !e->value) { e->value = 1; snprintf(e->vname, sizeof e->vname, "%s", name); e->lineval = line; }
}

/* the module t and all it passes on */
static void lands_whole(int n, int t, int type, int spec_target, const char *local, int reexp, int depth) {
    if (t < 0 || depth > 12) return;
    lands(n, t, "(whole module)", type, spec_target, local, 1, reexp);
    for (int k = 0; k < syms[t].nx; k++) if (syms[t].x[k].target >= 0)
        lands_whole(n, syms[t].x[k].target, type || syms[t].x[k].type, spec_target, local, reexp, depth + 1);
}

static void item(int n, int target, const char *name, const char *local, int type, int reexp) {
    int f = fileof[n];
    (void)f;
    if (!*name) { lands(n, target, "(side effect)", type, target, "", 0, reexp); return; }
    if (!strcmp(name, "*")) { lands_whole(n, target, type, target, "", reexp, 0); return; }
    int hops[64], nh = 0;
    Found r;
    if (!find_name(target, name, 0, hops, &nh, &r)) { n_unfound_names++; outc[n].noname++; lands(n, target, name, type, target, local, 0, reexp); return; }
    if (r.whole) lands_whole(n, r.file, type || r.type, target, local, reexp, 0);
    else lands(n, r.file, name, type || r.type, target, local, 0, reexp);
}

/* file indexes reached by import("x").Name in a type position */
static int dyn_type_only(int f, int target) {
    char *src = slurp(files[f].path, NULL);
    lex(src);
    free(src);
    int types = 0, values = 0;
    for (int i = 0; i + 3 < ntk; i++) {
        if (!(tk[i].t == 'i' && !strcmp(tk[i].s, "import") && is(i + 1, "(") && str(i + 2))) continue;
        int hit = 0;
        for (int k = 0; k < files[f].nout; k++) {
            Edge *e = &edges[files[f].out[k]];
            if (e->to == target && !strcmp(e->spec, tk[i + 2].s)) hit = 1;
        }
        if (!hit) continue;
        int typepos = is(i - 1, "typeof") || (is(i + 3, ")") && is(i + 4, ".") && !is(i - 1, "await") && !is(i - 1, "return")
                      && !is(i + 5, "then") && !is(i + 5, "catch"));
        if (typepos) types++; else values++;
    }
    return types && !values;
}

static int builtin(const char *s) {
    static const char *B[] = { "assert", "async_hooks", "buffer", "child_process", "cluster", "crypto", "dns", "events", "fs", "http", "http2", "https", "module", "net", "os", "path", "perf_hooks", "process", "querystring", "readline", "stream", "string_decoder", "timers", "tls", "tty", "url", "util", "vm", "worker_threads", "zlib", "dgram", "console", "constants" };
    if (starts(s, "node:")) return 1;
    size_t n = strcspn(s, "/");
    for (size_t i = 0; i < sizeof B / sizeof *B; i++) if (strlen(B[i]) == n && !strncmp(s, B[i], n)) return 1;
    return 0;
}

/* specifiers no file of the tree answers: builtin, npm package, or unresolved */
static void externals(int n) {
    static char names[256][96];
    int nnm = 0, f = fileof[n];
    char *src = slurp(files[f].path, NULL);
    lex(src);
    free(src);
    for (int i = 0; i < ntk; i++) {
        if (tk[i].t != 's') continue;
        int spec = is(i - 1, "from") || is(i - 1, "import") || (is(i - 1, "(") && (is(i - 2, "import") || is(i - 2, "require")));
        const char *s = tk[i].s;
        if (!spec || !*s || strchr(s, ' ')) continue;
        int found = 0;
        for (int k = 0; k < files[f].nout; k++) if (!strcmp(edges[files[f].out[k]].spec, s)) { found = 1; break; }
        if (found) continue;
        if (*s == '.' || *s == '#' || starts(s, "@/") || starts(s, "@zcode/")) { n_unres_spec++; outc[n].unres++; continue; }
        char name[96];
        size_t l = strcspn(s, "/");
        if (*s == '@' && s[l]) l += 1 + strcspn(s + l + 1, "/");
        snprintf(name, sizeof name, "%.*s", (int)l, s);
        int dup = 0;
        for (int k = 0; k < nnm; k++) if (!strcmp(names[k], name)) dup = 1;
        if (dup || nnm == 256) continue;
        strcpy(names[nnm++], name);
        if (builtin(s)) outc[n].builtin++; else outc[n].npm++;
    }
}

/* ---- components (Tarjan) ---- */
static int ix[MX], lw[MX], on[MX], stk[MX], sp, ctr, ncomp, comp[MX];
static int use_value, skip_edge = -1;
static int has(int v, int w) {
    int e = em[v][w];
    return e && e - 1 != skip_edge && (!use_value || fe[e - 1].value);
}
static void tarjan(int v) {
    ix[v] = lw[v] = ++ctr; stk[sp++] = v; on[v] = 1;
    for (int w = 0; w < nn; w++) {
        if (!has(v, w)) continue;
        if (!ix[w]) { tarjan(w); if (lw[w] < lw[v]) lw[v] = lw[w]; }
        else if (on[w] && ix[w] < lw[v]) lw[v] = ix[w];
    }
    if (lw[v] == ix[v]) {
        int w;
        do { w = stk[--sp]; on[w] = 0; comp[w] = ncomp; } while (w != v);
        ncomp++;
    }
}
static void components(int *c, int *size, int *layer) {
    memset(ix, 0, sizeof ix);
    sp = ctr = ncomp = 0;
    for (int v = 0; v < nn; v++) if (!ix[v]) tarjan(v);
    static int cs[MX], cl[MX];
    for (int g = 0; g < ncomp; g++) cs[g] = cl[g] = 0;
    for (int v = 0; v < nn; v++) cs[comp[v]]++;
    /* Tarjan emits a component after every component it imports */
    for (int g = 0; g < ncomp; g++)
        for (int v = 0; v < nn; v++) if (comp[v] == g)
            for (int w = 0; w < nn; w++) if (has(v, w) && comp[w] != g && cl[comp[w]] + 1 > cl[g]) cl[g] = cl[comp[w]] + 1;
    for (int v = 0; v < nn; v++) { c[v] = comp[v]; size[v] = cs[comp[v]]; layer[v] = cl[comp[v]]; }
}

static const char *path_of(int n) { return files[fileof[n]].path; }
static int cmpnode(const void *a, const void *b) { return strcmp(path_of(*(const int *)a), path_of(*(const int *)b)); }
static int cmpedge(const void *a, const void *b) {
    const FE *x = &fe[*(const int *)a], *y = &fe[*(const int *)b];
    int c = strcmp(path_of(x->from), path_of(y->from));
    return c ? c : strcmp(path_of(x->to), path_of(y->to));
}

#define SRC "packages/services/src/"
/* directory of packages/services/src; a file directly in src is its own */
static void dir_of(const char *p, char *out) {
    if (!starts(p, SRC)) { snprintf(out, 200, "(outside src)"); return; }
    const char *r = p + strlen(SRC), *s = strchr(r, '/');
    if (s) snprintf(out, 200, "%.*s", (int)(s - r), r);
    else snprintf(out, 200, "(root)/%s", r);
}

typedef struct { char name[200]; int files, lo, hi, dirlayer; long lines; } Dir;
static Dir dirs[MX]; static int ndirs;
static int cmpdir(const void *a, const void *b) {
    const Dir *x = a, *y = b;
    int s = (y->hi - y->lo) - (x->hi - x->lo);
    if (s) return s;
    if (y->files != x->files) return y->files - x->files;
    return strcmp(x->name, y->name);
}

static const char *CIRCLE[3] = { "project-storage", "session", "zcode-agent" };
static int circle_dir(int n) {
    char d[200];
    dir_of(path_of(n), d);
    for (int i = 0; i < 3; i++) if (!strcmp(d, CIRCLE[i])) return i;
    return -1;
}
/* is the graph of the three directories acyclic without the file edge `skip` */
static int dirs_open(int skip, int value_only) {
    int a[3][3] = { { 0 } };
    for (int i = 0; i < nfe; i++) {
        /* a cut removes one import statement: all edges of that file and line */
        if ((skip >= 0 && fe[i].from == fe[skip].from && fe[i].line == fe[skip].line) || (value_only && !fe[i].value)) continue;
        int x = circle_dir(fe[i].from), y = circle_dir(fe[i].to);
        if (x >= 0 && y >= 0 && x != y) a[x][y] = 1;
    }
    for (int k = 0; k < 3; k++) for (int i = 0; i < 3; i++) for (int j = 0; j < 3; j++) if (a[i][k] && a[k][j]) a[i][j] = 1;
    return !a[0][0] && !a[1][1] && !a[2][2];
}

int main(int argc, char **argv) {
    if (argc != 7) { fprintf(stderr, "usage: ROOT PKG_JQ LEDGER ORDER_FILES ORDER OUT_DIR\n"); return 2; }
    root = argv[1];
    const char *out = argv[6];
    excluded_f = out_open(out, "needs-excluded.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    load_packages(argv[2]);
    load_ledger(argv[3]);
    banned_init();
    syms = calloc((size_t)nfiles, sizeof *syms);
    unres = out_open(out, "needs-unres.tsv");
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    fclose(unres);

    node_of = malloc(sizeof *node_of * (size_t)nfiles);
    for (int i = 0; i < nfiles; i++) node_of[i] = -1;
    int crate_rows = 0;
    long max_scc = 0, max_layer = 0;
    for (int i = 0; i < nrows; i++) {
        if (strcmp(rows[i].f[3], CRATE)) {
            if (atol(rows[i].f[5]) > max_scc) max_scc = atol(rows[i].f[5]);
            if (atol(rows[i].f[7]) > max_layer) max_layer = atol(rows[i].f[7]);
            continue;
        }
        crate_rows++;
        if (rows[i].file < 0) { printf("NOT FOUND %s\n", rows[i].f[11]); continue; }
        if (nn == MX) return 2;
        fileof[nn] = rows[i].file; rowof[nn] = i; node_of[rows[i].file] = nn++;
    }
    printf("ledger rows of %s: %d, paths found: %d\n", CRATE, crate_rows, nn);
    seenfile = calloc((size_t)nn * (size_t)nfiles, 1);

    for (int n = 0; n < nn; n++) {
        int f = fileof[n];
        long len;
        char *src = slurp(files[f].path, &len);
        for (long i = 0; i < len; i++) ln[n] += src[i] == '\n';
        free(src);
        for (int k = 0; k < syms[f].ni; k++) {
            Imp *m = &syms[f].i[k];
            int type = m->type;
            if (!strcmp(m->name, "*") && !*m->local && !type) {
                n_dyn++;
                if (dyn_type_only(f, m->target)) { type = 1; n_dyn_type++; }
                else printf("import() counted as value: %s -> %s\n", files[f].path, files[m->target].path);
            }
            item(n, m->target, m->name, m->local, type, 0);
        }
        for (int k = 0; k < syms[f].nx; k++) {
            Xp *x = &syms[f].x[k];
            if (x->target < 0) continue;
            if (!x->orig) lands_whole(n, x->target, x->type, x->target, "", 1, 0);
            else item(n, x->target, x->orig, x->name, x->type, 1);
        }
        externals(n);
    }

    static int c[MX], sz[MX], la[MX], vc[MX], vsz[MX], vla[MX], order[MX];
    use_value = 0; components(c, sz, la);
    use_value = 1; components(vc, vsz, vla);
    use_value = 0;
    for (int i = 0; i < nn; i++) order[i] = i;
    qsort(order, (size_t)nn, sizeof *order, cmpnode);

    /* component numbers: by layer, then by the first path, after max_scc */
    static long num[MX], vnum[MX];
    long next = max_scc;
    int maxla = 0, maxvla = 0;
    for (int i = 0; i < nn; i++) { if (la[i] > maxla) maxla = la[i]; if (vla[i] > maxvla) maxvla = vla[i]; }
    for (int l = 0; l <= maxla; l++)
        for (int i = 0; i < nn; i++) {
            int v = order[i];
            if (la[v] != l || num[v]) continue;
            next++;
            for (int w = 0; w < nn; w++) if (c[w] == c[v]) num[w] = next;
        }
    next = 0;
    for (int i = 0; i < nn; i++) {
        int v = order[i];
        if (vsz[v] < 2 || vnum[v]) continue;
        next++;
        for (int w = 0; w < nn; w++) if (vc[w] == vc[v]) vnum[w] = next;
    }

    static int ov[MX], ot[MX], iv[MX], it_[MX];
    long nval = 0, nwhole = 0, nre = 0;
    for (int i = 0; i < nfe; i++) {
        if (fe[i].value) { ov[fe[i].from]++; iv[fe[i].to]++; nval++; }
        else { ot[fe[i].from]++; it_[fe[i].to]++; }
        nwhole += fe[i].whole; nre += fe[i].reexp;
    }

    FILE *o = out_open(out, "service-files.tsv");
    fprintf(o, "id\tpath\tlines\tcomponent\tcomponent_size\tlayer\tout_value\tout_type\tin_value\tin_type\tvalue_component\tvalue_component_size\tvalue_layer\n");
    for (int i = 0; i < nn; i++) {
        int v = order[i];
        Row *r = &rows[rowof[v]];
        fprintf(o, "%s\t%s\t%ld\t%ld\t%d\t%d\t%d\t%d\t%d\t%d\t%ld\t%d\t%d\n", r->f[0], path_of(v), ln[v], num[v], sz[v], la[v], ov[v], ot[v], iv[v], it_[v], vnum[v], vsz[v], vla[v]);
    }
    fclose(o);

    long chg6 = 0, chg7 = 0, chg8 = 0;
    o = out_open(out, "proposed-scc-layer.tsv");
    fprintf(o, "id\tscc\tscc_size\tlayer\tledger_scc\tledger_scc_size\tledger_layer\tpath\n");
    for (int i = 0; i < nn; i++) {
        int v = order[i];
        Row *r = &rows[rowof[v]];
        chg6 += atol(r->f[5]) != num[v]; chg7 += atol(r->f[6]) != sz[v]; chg8 += atol(r->f[7]) != 82 + la[v];
        fprintf(o, "%s\t%ld\t%d\t%d\t%s\t%s\t%s\t%s\n", r->f[0], num[v], sz[v], 82 + la[v], r->f[5], r->f[6], r->f[7], path_of(v));
    }
    fclose(o);

    static int eo[60000];
    if (nfe > 60000) return 2;
    for (int i = 0; i < nfe; i++) eo[i] = i;
    qsort(eo, (size_t)nfe, sizeof *eo, cmpedge);
    o = out_open(out, "service-file-edges.tsv");
    fprintf(o, "from\tto\tkind\tline\tname\twhole\treexport\n");
    for (int i = 0; i < nfe; i++) {
        FE *e = &fe[eo[i]];
        fprintf(o, "%s\t%s\t%s\t%d\t%s\t%d\t%d\n", path_of(e->from), path_of(e->to), e->value ? "value" : "type", e->value ? e->lineval : e->line, e->value ? e->vname : e->name, e->whole, e->reexp);
    }
    fclose(o);
    o = out_open(out, "service-file-sample.tsv");
    for (int k = 0; k < 10 && nfe >= 10; k++) {
        FE *e = &fe[eo[k * (nfe / 10)]];
        fprintf(o, "%s\t%d\t%s\t%s\t%s\n", path_of(e->from), e->value ? e->lineval : e->line, e->value ? e->vname : e->name, path_of(e->to), e->value ? "value" : "type");
    }
    fclose(o);

    o = out_open(out, "service-file-outside.tsv");
    fprintf(o, "path\tother_ledger_files\tfiles_in_no_row\tnpm_packages\tnode_builtins\tunresolved_specifiers\tnames_not_found\n");
    Out tot = { 0 };
    for (int i = 0; i < nn; i++) {
        int v = order[i];
        Out *x = &outc[v];
        tot.ledger_other += x->ledger_other; tot.norow += x->norow; tot.npm += x->npm; tot.builtin += x->builtin; tot.unres += x->unres; tot.noname += x->noname;
        fprintf(o, "%s\t%d\t%d\t%d\t%d\t%d\t%d\n", path_of(v), x->ledger_other, x->norow, x->npm, x->builtin, x->unres, x->noname);
    }
    fclose(o);

    /* components of more than one file, all edges and value edges */
    o = out_open(out, "service-file-components.tsv");
    fprintf(o, "graph\tcomponent\trecord\tfile\tlines_or_line\tname\tto\tkind\tlargest_left_if_cut\n");
    for (int g = 0; g < 2; g++) {
        static char done[MX];
        memset(done, 0, sizeof done);
        use_value = g;
        for (int i = 0; i < nn; i++) {
            int v = order[i];
            int *gc = g ? vc : c, *gs = g ? vsz : sz;
            long cn = g ? vnum[v] : num[v];
            if (gs[v] < 2 || done[v]) continue;
            for (int j = 0; j < nn; j++) if (gc[order[j]] == gc[v]) {
                done[order[j]] = 1;
                fprintf(o, "%s\t%ld\tfile\t%s\t%ld\t-\t-\t-\t-\n", g ? "value" : "all", cn, path_of(order[j]), ln[order[j]]);
            }
            for (int j = 0; j < nfe; j++) {
                FE *e = &fe[eo[j]];
                if (gc[e->from] != gc[v] || gc[e->to] != gc[v] || (g && !e->value)) continue;
                static int c2[MX], s2[MX], l2[MX];
                skip_edge = eo[j];
                components(c2, s2, l2);
                skip_edge = -1;
                int largest = 0;
                for (int w = 0; w < nn; w++) if (gc[w] == gc[v] && s2[w] > largest) largest = s2[w];
                fprintf(o, "%s\t%ld\tedge\t%s\t%d\t%s\t%s\t%s\t%d\n", g ? "value" : "all", cn, path_of(e->from), e->value ? e->lineval : e->line,
                        e->value ? e->vname : e->name, path_of(e->to), e->value ? "value" : "type", largest);
            }
        }
    }
    use_value = 0;
    /* the three directories of run 3 */
    for (int j = 0; j < nfe; j++) {
        FE *e = &fe[eo[j]];
        int x = circle_dir(e->from), y = circle_dir(e->to);
        if (x < 0 || y < 0 || x == y) continue;
        fprintf(o, "dirs\t0\tedge\t%s\t%d\t%s\t%s\t%s\t%s\n", path_of(e->from), e->value ? e->lineval : e->line, e->value ? e->vname : e->name,
                path_of(e->to), e->value ? "value" : "type", dirs_open(eo[j], 0) ? "cut-opens-dirs" : "-");
    }
    fclose(o);

    /* directories: spread of file layers beside run 3's directory layer */
    for (int i = 0; i < nn; i++) {
        int v = order[i], d;
        char name[200];
        dir_of(path_of(v), name);
        for (d = 0; d < ndirs; d++) if (!strcmp(dirs[d].name, name)) break;
        if (d == ndirs) { snprintf(dirs[d].name, 200, "%s", name); dirs[d].lo = 1 << 20; dirs[d].hi = -1; dirs[d].dirlayer = -1; ndirs++; }
        dirs[d].files++; dirs[d].lines += ln[v];
        if (la[v] < dirs[d].lo) dirs[d].lo = la[v];
        if (la[v] > dirs[d].hi) dirs[d].hi = la[v];
    }
    FILE *in = fopen(argv[5], "r");
    if (!in) { perror(argv[5]); return 2; }
    static char line[65536];
    while (fgets(line, sizeof line, in)) {
        char *col[4] = { line };
        int k = 1;
        for (char *s = line; k < 4 && (s = strchr(s, '\t')); k++) { *s++ = 0; col[k] = s; }
        if (k < 4) continue;
        char *t = strchr(col[3], '\t');
        if (t) *t = 0;
        for (int d = 0; d < ndirs; d++) if (!strcmp(dirs[d].name, col[3])) dirs[d].dirlayer = atoi(col[0]);
    }
    fclose(in);
    (void)argv[4];
    qsort(dirs, (size_t)ndirs, sizeof *dirs, cmpdir);
    o = out_open(out, "service-file-dirs.tsv");
    fprintf(o, "directory\tfiles\tlines\tlowest_file_layer\thighest_file_layer\tspread\tdirectory_layer_run3\n");
    for (int d = 0; d < ndirs; d++)
        fprintf(o, "%s\t%d\t%ld\t%d\t%d\t%d\t%d\n", dirs[d].name, dirs[d].files, dirs[d].lines, dirs[d].lo, dirs[d].hi, dirs[d].hi - dirs[d].lo, dirs[d].dirlayer);
    fclose(o);

    /* the section of the plan */
    o = out_open(out, "service-files-section.md");
    long total = 0;
    for (int i = 0; i < nn; i++) total += ln[i];
    int comps = 0, multi = 0, multif = 0, vmulti = 0, vmultif = 0;
    { int seen = 0, vseen = 0;
      for (int i = 0; i < nn; i++) {
          int v = order[i], first = 1, vfirst = 1;
          for (int j = 0; j < i; j++) { if (c[order[j]] == c[v]) first = 0; if (vc[order[j]] == vc[v]) vfirst = 0; }
          comps += first;
          if (sz[v] > 1) { multif++; multi += first; }
          if (vsz[v] > 1) { vmultif++; vmulti += vfirst; }
      }
      (void)seen; (void)vseen; }
    fprintf(o, "## File by file\n\n");
    fprintf(o, "Written by `lanes/t25/files.c` (run 4), spliced in by `lanes/t25/section.awk`:\n\n");
    fprintf(o, "    tcc -Wall -Werror -run L/files.c ROOT lanes/t24/tools/pkg.jq R/ledger/port.tsv \\\n        L/service-order-files.tsv L/service-order.tsv L\n");
    fprintf(o, "    awk -v sec=L/service-files-section.md -v out=L/SERVICES-PLAN.md -f L/section.awk L/SERVICES-PLAN.md\n\n");
    fprintf(o, "SCOPE: the %d files of the ledger's crate zc-services, %ld lines. Not the scope of the\nsections above (every non-test file of packages/services/src).\n\n", nn, total);
    fprintf(o, "- Edges (file imports file): %d, of them value %ld, type only %ld. Through a whole-module\n  import %ld, from a re-export statement %ld (first import of the pair).\n", nfe, nval, nfe - nval, nwhole, nre);
    fprintf(o, "- Components: %d. Of more than one file: %d (%d files); by value edges alone: %d (%d files).\n", comps, multi, multif, vmulti, vmultif);
    fprintf(o, "- Unresolved: %ld specifiers and %ld names not found, against %ld resolved import items:\n  %.3f percent.\n", n_unres_spec, n_unfound_names, n_resolved_items,
            100.0 * (double)(n_unres_spec + n_unfound_names) / (double)(n_resolved_items + n_unres_spec));
    fprintf(o, "- Imports that are no edge, summed over files (distinct per file): other ledger files %d,\n  files in no row %d, npm packages %d, node builtins %d.\n", tot.ledger_other, tot.norow, tot.npm, tot.builtin);
    fprintf(o, "- Dynamic or whole import() items: %ld, of them in a type position only: %ld.\n", n_dyn, n_dyn_type);
    fprintf(o, "- Against the ledger today: rows whose column 6 differs %ld, column 7 %ld, column 8 %ld.\n\n", chg6, chg7, chg8);
    fprintf(o, "### Layers of files\n\nThe ledger's column 8 would be 82 plus the layer (highest layer outside zc-services: %ld).\n\n| layer | files | lines | files (value edges alone) | lines (value edges alone) |\n|---|---|---|---|---|\n", max_layer);
    for (int l = 0; l <= maxla || l <= maxvla; l++) {
        long a = 0, al = 0, b = 0, bl = 0;
        for (int v = 0; v < nn; v++) { if (la[v] == l) { a++; al += ln[v]; } if (vla[v] == l) { b++; bl += ln[v]; } }
        fprintf(o, "| %d | %ld | %ld | %ld | %ld |\n", l, a, al, b, bl);
    }
    long z = 0, zl = 0, zi = 0;
    for (int v = 0; v < nn; v++) if (!la[v]) { z++; zl += ln[v]; zi += iv[v] + it_[v] > 0; }
    fprintf(o, "\n### Layer 0, the first that can be ported\n\n%ld files, %ld lines import none of the %d. %ld of them are imported by another of the %d.\nThey may still wait on files outside this set (service-file-outside.tsv).\n", z, zl, nn, zi, nn);
    fprintf(o, "\n### Components of more than one file\n\nThe closing edges (file, line, name) are in service-file-components.tsv.\n\n| graph | component | files | lines | edges |\n|---|---|---|---|---|\n");
    for (int g = 0; g < 2; g++) {
        static char done[MX];
        memset(done, 0, sizeof done);
        for (int i = 0; i < nn; i++) {
            int v = order[i];
            int *gc = g ? vc : c, *gs = g ? vsz : sz;
            if (gs[v] < 2 || done[v]) continue;
            long l = 0, ne = 0;
            for (int w = 0; w < nn; w++) if (gc[w] == gc[v]) { done[w] = 1; l += ln[w]; }
            for (int j = 0; j < nfe; j++) ne += gc[fe[j].from] == gc[v] && gc[fe[j].to] == gc[v] && (!g || fe[j].value);
            fprintf(o, "| %s | %ld | %d | %ld | %ld |\n", g ? "value" : "all", g ? vnum[v] : num[v], gs[v], l, ne);
        }
    }
    fprintf(o, "\n| graph | component | file | lines |\n|---|---|---|---|\n");
    for (int i = 0; i < nn; i++) { int v = order[i]; if (sz[v] > 1) fprintf(o, "| all | %ld | %s | %ld |\n", num[v], path_of(v) + strlen(SRC), ln[v]); }
    for (int i = 0; i < nn; i++) { int v = order[i]; if (vsz[v] > 1) fprintf(o, "| value | %ld | %s | %ld |\n", vnum[v], path_of(v) + strlen(SRC), ln[v]); }
    int spans = 0;
    for (int v = 0; v < nn; v++) if (sz[v] > 1 && circle_dir(v) >= 0)
        for (int w = 0; w < nn; w++) if (c[w] == c[v] && circle_dir(w) >= 0 && circle_dir(w) != circle_dir(v)) spans = 1;
    int openers = 0, dedges = 0, nstmt = 0;
    for (int j = 0; j < nfe; j++) {
        int x = circle_dir(fe[j].from), y = circle_dir(fe[j].to);
        if (x < 0 || y < 0 || x == y) continue;
        int first = 1;
        for (int k = 0; k < j; k++) if (fe[k].from == fe[j].from && fe[k].line == fe[j].line) {
            int a = circle_dir(fe[k].from), b = circle_dir(fe[k].to);
            if (a >= 0 && b >= 0 && a != b) first = 0;
        }
        dedges++; nstmt += first; openers += first && dirs_open(j, 0);
    }
    fprintf(o, "\n### The circle project-storage, session, zcode-agent\n\nBetween FILES: %s.\nBetween these three DIRECTORIES: %s with all edges, %s with value edges alone.\nFile edges from one of the three to another: %d, made by %d import statements; statements that\nopen the directory circle when cut alone: %d. The edges of those statements:\n",
            spans ? "EXISTS (a component holds files of more than one of the three)" : "NONE (no component holds files of two of the three)",
            dirs_open(-1, 0) ? "no circle" : "a circle", dirs_open(-1, 1) ? "no circle" : "a circle", dedges, nstmt, openers);
    for (int j = 0; j < nfe; j++) {
        FE *e = &fe[eo[j]];
        int x = circle_dir(e->from), y = circle_dir(e->to);
        if (x < 0 || y < 0 || x == y || !dirs_open(eo[j], 0)) continue;
        fprintf(o, "- cut opens it: %s:%d imports %s from %s (%s).\n", path_of(e->from) + strlen(SRC), e->value ? e->lineval : e->line, e->value ? e->vname : e->name, path_of(e->to) + strlen(SRC), e->value ? "value" : "type");
    }
    fprintf(o, "\n### Where file layers contradict directory layers\n\nThe ten directories whose files lie furthest apart (all directories: service-file-dirs.tsv).\nThe directory layer is run 3's (over all non-test files).\n\n| directory | files | lines | lowest | highest | spread | directory layer |\n|---|---|---|---|---|---|---|\n");
    for (int d = 0; d < ndirs && d < 10; d++)
        fprintf(o, "| %s | %d | %ld | %d | %d | %d | %d |\n", dirs[d].name, dirs[d].files, dirs[d].lines, dirs[d].lo, dirs[d].hi, dirs[d].hi - dirs[d].lo, dirs[d].dirlayer);
    fclose(o);

    printf("files %d lines %ld; edges %d (value %ld); max layer %d; multi components all %d (%d files), value %d (%d files)\n", nn, total, nfe, nval, maxla, multi, multif, vmulti, vmultif);
    printf("unresolved: spec %ld + names %ld of %ld resolved + spec = %.3f percent\n", n_unres_spec, n_unfound_names, n_resolved_items,
           100.0 * (double)(n_unres_spec + n_unfound_names) / (double)(n_resolved_items + n_unres_spec));
    printf("max scc outside %ld, max layer outside %ld; ledger differs: col6 %ld col7 %ld col8 %ld; dyn %ld type-only %ld\n", max_scc, max_layer, chg6, chg7, chg8, n_dyn, n_dyn_type);
    return 0;
}
