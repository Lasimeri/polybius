/* Run 5, deliverable 2: the import graph of the LOGIC files of the graphical
 * interface. files.c (the graph of the services) is included: its resolver use,
 * its edges by name, its import("x") type test, its Tarjan components and layers.
 *   tcc -Wall -Werror -run logic-graph.c ROOT PKG_JQ LEDGER_TSV GUI_TSV LOGIC_FILES REPO OUT_DIR
 * Writes into OUT_DIR:
 *   logic-graph.tsv             one row per edge between two LOGIC files
 *   logic-graph-nodes.tsv       one row per node: component, layer, degrees, what lies outside
 *   logic-graph-outside.tsv     one row per (node, target outside the graph)
 *   logic-graph-components.tsv  files and closing edges of the components > 1
 *   logic-graph-screens.tsv     the SCREEN files that LOGIC imports, most importers first
 *   logic-graph-sample.tsv      10 edges, every (n/10)th in path order
 * WHERE an import outside the graph leads (first match): screen (gui.tsv class
 * SCREEN); services (ledger row of crate zc-services); stays-js (ledger class JS
 * with no rust_path); ported / skeleton / missing (a ledger row, by the state of
 * its Rust file, the rule of needs.c); gui:CLASS (no ledger row, another class of
 * gui.tsv); no-row; npm; builtin. kind value = some import of the pair is
 * neither `import type` nor a name declared as type or interface. */
#define MX 1100
#define OWN_OUTSIDE
#define main files_main
#include "files.c"
#undef main

static const char *repo_;
static char **gcls; static long *glines;
static char (*nkind)[16];

typedef struct { int n, t; int value; char where[24]; char name[96]; } O_;
static O_ *ol; static int nol, col_;
static int *olast;   /* [node*nfiles+t] index+1 */

static void add_outside(int n, int t, const char *where, const char *name, int value) {
    if (t >= 0) {
        size_t k = (size_t)n * (size_t)nfiles + (size_t)t;
        if (olast[k]) { if (value) ol[olast[k] - 1].value = 1; return; }
        olast[k] = nol + 1;
    } else {
        for (int i = nol - 1; i >= 0 && ol[i].n == n; i--)
            if (ol[i].t < 0 && !strcmp(ol[i].where, where) && !strcmp(ol[i].name, name)) { if (value) ol[i].value = 1; return; }
    }
    GROW(ol, nol, col_);
    O_ *o = &ol[nol++];
    o->n = n; o->t = t; o->value = value;
    snprintf(o->where, sizeof o->where, "%s", where);
    snprintf(o->name, sizeof o->name, "%s", name);
}

static int ledger_missing;
static const char *state_of(int t) {
    Row *r = &rows[files[t].ledger];
    if (!strcmp(r->f[3], "zc-services")) return "services";
    if (!strcmp(r->f[1], "JS") && !*r->f[12]) return "stays-js";
    char full[PATHN * 2];
    snprintf(full, sizeof full, "%s/%s", repo_, r->f[12]);
    FILE *f = fopen(full, "r");
    if (!f) { ledger_missing++; return "missing"; }
    static char a[65536];
    size_t n = fread(a, 1, sizeof a - 1, f);
    a[n] = 0;
    fclose(f);
    char *nl = strchr(a, '\n');
    if (nl && nl[1]) return "ported";
    if (nl) *nl = 0;
    return starts(a, "//! Port of") && ends(a, "Not yet ported.") ? "skeleton" : "ported";
}

static void outside(int n, int t) {
    char w[24];
    if (gcls[t] && !strcmp(gcls[t], "SCREEN")) snprintf(w, sizeof w, "screen");
    else if (files[t].ledger >= 0) snprintf(w, sizeof w, "%s", state_of(t));
    else if (gcls[t]) snprintf(w, sizeof w, "gui:%s", gcls[t]);
    else snprintf(w, sizeof w, "no-row");
    add_outside(n, t, w, files[t].path, !out_type);
}

/* specifiers no file of the tree answers, by name */
static void bare(int n) {
    char *src = slurp(files[fileof[n]].path, NULL);
    lex(src);
    free(src);
    int f = fileof[n];
    for (int i = 0; i < ntk; i++) {
        if (tk[i].t != 's') continue;
        int spec = is(i - 1, "from") || is(i - 1, "import") || (is(i - 1, "(") && (is(i - 2, "import") || is(i - 2, "require")));
        const char *s = tk[i].s;
        if (!spec || !*s || strchr(s, ' ')) continue;
        int found = 0;
        for (int k = 0; k < files[f].nout; k++) if (!strcmp(edges[files[f].out[k]].spec, s)) { found = 1; break; }
        if (found) continue;
        int type = 0;
        for (int j = i - 1; j >= 0 && j > i - 400; j--)
            if (is(j, "import") || is(j, "export")) { type = is(j + 1, "type") && !is(j + 2, "from") && !is(j + 2, ","); break; }
        if (is(i - 2, "typeof")) type = 1;
        if (*s == '.' || *s == '#' || starts(s, "@/") || starts(s, "@zcode/")) { n_unres_spec++; add_outside(n, -1, "unresolved", s, !type); continue; }
        char name[96];
        size_t l = strcspn(s, "/");
        if (*s == '@' && s[l]) l += 1 + strcspn(s + l + 1, "/");
        snprintf(name, sizeof name, "%.*s", (int)l, s);
        add_outside(n, -1, builtin(s) ? "builtin" : "npm", name, !type);
    }
}

static int file_of_path(const char *p) {
    int lo = 0, hi = nfiles - 1;
    while (lo <= hi) {
        int m = (lo + hi) / 2, c = strcmp(files[m].path, p);
        if (!c) return m;
        if (c < 0) lo = m + 1; else hi = m - 1;
    }
    return -1;
}

typedef struct { int t, all, value; } Scr;
static int by_heavy(const void *a, const void *b) {
    const Scr *x = a, *y = b;
    if (y->value != x->value) return y->value - x->value;
    if (y->all != x->all) return y->all - x->all;
    if (glines[y->t] != glines[x->t]) return glines[y->t] > glines[x->t] ? 1 : -1;
    return strcmp(files[x->t].path, files[y->t].path);
}
static int by_outside(const void *a, const void *b) {
    const O_ *x = a, *y = b;
    int c = strcmp(path_of(x->n), path_of(y->n));
    if (c) return c;
    c = strcmp(x->where, y->where);
    return c ? c : strcmp(x->name, y->name);
}

int main(int argc, char **argv) {
    if (argc != 8) { fprintf(stderr, "usage: ROOT PKG_JQ LEDGER GUI LOGIC_FILES REPO OUT_DIR\n"); return 2; }
    root = argv[1];
    repo_ = argv[6];
    const char *out = argv[7];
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

    static char line[65536];
    gcls = calloc((size_t)nfiles, sizeof *gcls);
    glines = calloc((size_t)nfiles, sizeof *glines);
    FILE *g = fopen(argv[4], "r");
    if (!g) { perror(argv[4]); return 2; }
    int first = 1;
    while (fgets(line, sizeof line, g)) {
        if (first) { first = 0; continue; }
        line[strcspn(line, "\n")] = 0;
        char *f[19] = { 0 }, *s = line;
        for (int i = 0; i < 19 && s; i++) { f[i] = s; s = strchr(s, '\t'); if (s) *s++ = 0; }
        if (!f[17]) continue;
        int t = file_of_path(f[1]);
        if (t < 0) continue;
        gcls[t] = strdup(f[17]);
        glines[t] = atol(f[2]);
    }
    fclose(g);

    node_of = malloc(sizeof *node_of * (size_t)nfiles);
    for (int i = 0; i < nfiles; i++) node_of[i] = -1;
    nkind = calloc(MX, sizeof *nkind);
    g = fopen(argv[5], "r");
    if (!g) { perror(argv[5]); return 2; }
    first = 1;
    int want = 0, kcol = -1;
    while (fgets(line, sizeof line, g)) {
        line[strcspn(line, "\n")] = 0;
        char *f[64] = { 0 }, *s = line;
        int nf = 0;
        while (s && nf < 64) { f[nf++] = s; s = strchr(s, '\t'); if (s) *s++ = 0; }
        if (first) { first = 0; for (int i = 0; i < nf; i++) if (!strcmp(f[i], "kind")) kcol = i; continue; }
        want++;
        int t = file_of_path(f[1]);
        if (t < 0 || kcol < 0) { printf("NOT FOUND %s\n", f[1]); continue; }
        if (nn == MX) return 2;
        snprintf(nkind[nn], sizeof *nkind, "%s", f[kcol]);
        fileof[nn] = t; node_of[t] = nn++;
    }
    fclose(g);
    printf("LOGIC rows %d, paths found %d\n", want, nn);
    int in_ledger = 0;
    for (int n = 0; n < nn; n++) in_ledger += files[fileof[n]].ledger >= 0;
    printf("nodes that the ledger already holds %d\n", in_ledger);
    seenfile = calloc(1, 1);
    olast = calloc((size_t)nn * (size_t)nfiles, sizeof *olast);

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
            }
            item(n, m->target, m->name, m->local, type, 0);
        }
        for (int k = 0; k < syms[f].nx; k++) {
            Xp *x = &syms[f].x[k];
            if (x->target < 0) continue;
            if (!x->orig) lands_whole(n, x->target, x->type, x->target, "", 1, 0);
            else item(n, x->target, x->orig, x->name, x->type, 1);
        }
        bare(n);
    }

    static int c[MX], sz[MX], la[MX], vc[MX], vsz[MX], vla[MX], order[MX];
    use_value = 0; components(c, sz, la);
    use_value = 1; components(vc, vsz, vla);
    use_value = 0;
    for (int i = 0; i < nn; i++) order[i] = i;
    qsort(order, (size_t)nn, sizeof *order, cmpnode);

    /* component numbers from 1, by layer then first path */
    static long num[MX], vnum[MX];
    long next = 0;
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
    long nval = 0;
    for (int i = 0; i < nfe; i++) {
        if (fe[i].value) { ov[fe[i].from]++; iv[fe[i].to]++; nval++; }
        else { ot[fe[i].from]++; it_[fe[i].to]++; }
    }

    int *eo = malloc(sizeof *eo * (size_t)(nfe + 1));
    for (int i = 0; i < nfe; i++) eo[i] = i;
    qsort(eo, (size_t)nfe, sizeof *eo, cmpedge);
    FILE *o = out_open(out, "logic-graph.tsv");
    fprintf(o, "from\tto\tkind\tline\tname\twhole\treexport\n");
    for (int i = 0; i < nfe; i++) {
        FE *e = &fe[eo[i]];
        fprintf(o, "%s\t%s\t%s\t%d\t%s\t%d\t%d\n", path_of(e->from), path_of(e->to), e->value ? "value" : "type", e->value ? e->lineval : e->line, e->value ? e->vname : e->name, e->whole, e->reexp);
    }
    fclose(o);
    o = out_open(out, "logic-graph-sample.tsv");
    for (int k = 0; k < 10 && nfe >= 10; k++) {
        FE *e = &fe[eo[k * (nfe / 10)]];
        fprintf(o, "%s\t%d\t%s\t%s\t%s\n", path_of(e->from), e->value ? e->lineval : e->line, e->value ? e->vname : e->name, path_of(e->to), e->value ? "value" : "type");
    }
    fclose(o);

    static const char *W[] = { "screen", "services", "stays-js", "ported", "skeleton", "missing", "no-row", "gui:", "npm", "builtin", "unresolved" };
    enum { NW = 11 };
    static int cnt[MX][NW][2];
    qsort(ol, (size_t)nol, sizeof *ol, by_outside);
    o = out_open(out, "logic-graph-outside.tsv");
    fprintf(o, "path\twhere\tkind\ttarget\n");
    for (int i = 0; i < nol; i++) {
        O_ *x = &ol[i];
        fprintf(o, "%s\t%s\t%s\t%s\n", path_of(x->n), x->where, x->value ? "value" : "type", x->name);
        for (int w = 0; w < NW; w++)
            if (!strcmp(x->where, W[w]) || (w == 7 && starts(x->where, "gui:"))) cnt[x->n][w][x->value]++;
    }
    fclose(o);

    o = out_open(out, "logic-graph-nodes.tsv");
    fprintf(o, "path\tlines\tkind\tcomponent\tcomponent_size\tlayer\tout_value\tout_type\tin_value\tin_type\tvalue_component\tvalue_component_size\tvalue_layer");
    for (int w = 0; w < NW; w++) fprintf(o, "\t%s_value\t%s_type", w == 7 ? "gui_other" : W[w], w == 7 ? "gui_other" : W[w]);
    fprintf(o, "\n");
    for (int i = 0; i < nn; i++) {
        int v = order[i];
        fprintf(o, "%s\t%ld\t%s\t%ld\t%d\t%d\t%d\t%d\t%d\t%d\t%ld\t%d\t%d", path_of(v), ln[v], nkind[v], num[v], sz[v], la[v], ov[v], ot[v], iv[v], it_[v], vnum[v], vsz[v], vla[v]);
        for (int w = 0; w < NW; w++) fprintf(o, "\t%d\t%d", cnt[v][w][1], cnt[v][w][0]);
        fprintf(o, "\n");
    }
    fclose(o);

    Scr *scr = calloc((size_t)nfiles, sizeof *scr);
    for (int i = 0; i < nfiles; i++) scr[i].t = i;
    for (int i = 0; i < nol; i++) if (ol[i].t >= 0 && !strcmp(ol[i].where, "screen")) { scr[ol[i].t].all++; scr[ol[i].t].value += ol[i].value; }
    int ns = 0;
    for (int i = 0; i < nfiles; i++) if (scr[i].all) scr[ns++] = scr[i];
    qsort(scr, (size_t)ns, sizeof *scr, by_heavy);
    o = out_open(out, "logic-graph-screens.tsv");
    fprintf(o, "screen_file\tlines\tlogic_importers_value\tlogic_importers_all\n");
    for (int i = 0; i < ns; i++) fprintf(o, "%s\t%ld\t%d\t%d\n", files[scr[i].t].path, glines[scr[i].t], scr[i].value, scr[i].all);
    fclose(o);

    o = out_open(out, "logic-graph-components.tsv");
    fprintf(o, "graph\tcomponent\trecord\tfile\tlines_or_line\tname\tto\tkind\tlargest_left_if_cut\n");
    int multi[2] = { 0, 0 }, mfiles[2] = { 0, 0 };
    for (int gv = 0; gv < 2; gv++) {
        static char done[MX];
        memset(done, 0, sizeof done);
        use_value = gv;
        for (int i = 0; i < nn; i++) {
            int v = order[i];
            int *gc = gv ? vc : c, *gs = gv ? vsz : sz;
            long cn = gv ? vnum[v] : num[v];
            if (gs[v] < 2 || done[v]) continue;
            multi[gv]++;
            for (int j = 0; j < nn; j++) if (gc[order[j]] == gc[v]) {
                done[order[j]] = 1;
                mfiles[gv]++;
                fprintf(o, "%s\t%ld\tfile\t%s\t%ld\t-\t-\t-\t-\n", gv ? "value" : "all", cn, path_of(order[j]), ln[order[j]]);
            }
            for (int j = 0; j < nfe; j++) {
                FE *e = &fe[eo[j]];
                if (gc[e->from] != gc[v] || gc[e->to] != gc[v] || (gv && !e->value)) continue;
                static int c2[MX], s2[MX], l2[MX];
                skip_edge = eo[j];
                components(c2, s2, l2);
                skip_edge = -1;
                int largest = 0;
                for (int w = 0; w < nn; w++) if (gc[w] == gc[v] && s2[w] > largest) largest = s2[w];
                fprintf(o, "%s\t%ld\tedge\t%s\t%d\t%s\t%s\t%s\t%d\n", gv ? "value" : "all", cn, path_of(e->from), e->value ? e->lineval : e->line,
                        e->value ? e->vname : e->name, path_of(e->to), e->value ? "value" : "type", largest);
            }
        }
    }
    use_value = 0;
    fclose(o);
    long nlines = 0;
    for (int n = 0; n < nn; n++) nlines += ln[n];
    printf("files %d lines %ld; edges %d (value %ld); max layer %d, value %d; multi components all %d (%d files), value %d (%d files)\n",
           nn, nlines, nfe, nval, maxla, maxvla, multi[0], mfiles[0], multi[1], mfiles[1]);
    long denom = n_resolved_items + n_unres_spec;
    printf("unresolved: spec %ld + names %ld of %ld resolved + spec = %.3f percent; dyn %ld type-only %ld; ledger rust file missing %d\n",
           n_unres_spec, n_unfound_names, denom, 100.0 * (double)(n_unres_spec + n_unfound_names) / (double)denom, n_dyn, n_dyn_type, ledger_missing);
    return 0;
}
