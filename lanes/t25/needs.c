/* What each GUI file needs: every import of every SCREEN and LOGIC file of
 * gui.tsv, resolved BY NAME to the defining file and joined to the port ledger.
 *   tcc -Wall -Werror -run needs.c ROOT LEDGER_TSV GUI_TSV CENSUS_TSV PKG_JQ PORT_REPO OUT_DIR
 * Writes OUT_DIR/needs.tsv, gui-edges.tsv (all non-test GUI importers),
 * needs-unres.tsv and needs-excluded.tsv. census_lib.h is made by copy.awk. */
#include "census_lib.h"

typedef struct { int from, t, ni, nx; char kind; char *spec; } Call;
static Call *calls; static int ncalls, ccalls;

static void rec_call(int from, const char *spec, char kind, int t) {
    GROW(calls, ncalls, ccalls);
    Call *c = &calls[ncalls++];
    c->from = from; c->t = t; c->kind = kind; c->spec = strdup(spec);
    c->ni = syms[from].ni; c->nx = syms[from].nx;
}

/* gui.tsv and census.tsv facts per file index */
static char **gclass, **garea; static int *incensus; static long *glines;
static char **where_cache;
static const char *repo;
static long n_oneline_other, n_notfound, n_wholebarrel;

static char *field(char *line, int n) {   /* n-th tab field (1-based), a copy */
    char *s = line;
    for (int i = 1; i < n && s; i++) { s = strchr(s, '\t'); if (s) s++; }
    if (!s) return strdup("");
    size_t l = strcspn(s, "\t\n");
    char *r = malloc(l + 1);
    memcpy(r, s, l); r[l] = 0;
    return r;
}

static void load_tables(const char *gui, const char *census) {
    static char line[65536];
    FILE *f = fopen(gui, "r");
    if (!f) { perror(gui); exit(2); }
    long miss = 0, total = 0;
    int first = 1;
    while (fgets(line, sizeof line, f)) {
        if (first) { first = 0; continue; }
        char *p = field(line, 2);
        int i = find_file(p);
        total++;
        if (i < 0) { miss++; free(p); continue; }
        gclass[i] = field(line, 18);
        garea[i] = field(line, 19);
        free(p);
    }
    fclose(f);
    printf("gui.tsv rows %ld, not found by the walk %ld\n", total, miss);
    f = fopen(census, "r");
    if (!f) { perror(census); exit(2); }
    first = 1;
    while (fgets(line, sizeof line, f)) {
        if (first) { first = 0; continue; }
        char *p = field(line, 2);
        int i = find_file(p);
        if (i >= 0) incensus[i] = 1;
        free(p);
    }
    fclose(f);
}

static const char *ledger_state(int t) {
    char full[PATHN * 2];
    snprintf(full, sizeof full, "%s/%s", repo, rows[files[t].ledger].f[12]);
    FILE *f = fopen(full, "r");
    if (!f) return "LEDGER-MISSING-FILE";
    static char a[65536];
    size_t n = fread(a, 1, sizeof a - 1, f);
    a[n] = 0;
    fclose(f);
    char *nl = strchr(a, '\n');
    if (nl && nl[1]) return "PORTED";
    if (nl) *nl = 0;
    if (starts(a, "//! Port of") && ends(a, "Not yet ported.")) return "SKELETON";
    n_oneline_other++;
    return "PORTED";
}

static const char *where_of(int t) {
    if (where_cache[t]) return where_cache[t];
    const char *w;
    if (files[t].ledger >= 0 && !strcmp(rows[files[t].ledger].f[1], "JS") && !*rows[files[t].ledger].f[12]) w = "STAYS-JS";
    else if (files[t].ledger >= 0) w = ledger_state(t);
    else if (gclass[t]) w = !strcmp(gclass[t], "LOGIC") ? "GUI-LOGIC" : !strcmp(gclass[t], "SCREEN") ? "GUI-SCREEN" : "GUI-OTHER";
    else w = "OUTSIDE-LEDGER";
    where_cache[t] = (char *)w;
    return w;
}

static int gui_package(const char *p) {
    static const char *G[5] = { "packages/ui/", "packages/desktop/", "packages/server/", "packages/client/", "packages/zcode-server-cli/" };
    for (int i = 0; i < 5; i++) if (starts(p, G[i])) return 1;
    return 0;
}

/* a relative or @/ specifier that names an existing file which is not a source module */
static int asset_of(int from, const char *spec0, char *out) {
    char spec[PATHN], d[PATHN], j[PATHN * 2];
    snprintf(spec, sizeof spec, "%s", spec0);
    char *q = strchr(spec, '?');
    if (q) *q = 0;
    snprintf(d, sizeof d, "%s", files[from].path);
    char *sl = strrchr(d, '/');
    if (sl) *sl = 0;
    if (spec[0] == '.') snprintf(j, sizeof j, "%s/%s", d, spec);
    else if (starts(spec, "@/")) {
        char *src = strstr(d, "/src");
        if (!src) return 0;
        snprintf(j, sizeof j, "%.*s/src/%s", (int)(src - d), d, spec + 2);
    } else return 0;
    if (!normalise(j, out)) return 0;
    char full[PATHN * 2];
    snprintf(full, sizeof full, "%s/%s", root, out);
    struct stat st;
    return !stat(full, &st) && S_ISREG(st.st_mode);
}

static void package_name(const char *spec, char *out) {
    const char *s = strchr(spec, '/');
    if (spec[0] == '@' && s) s = strchr(s + 1, '/');
    if (s) snprintf(out, PATHN, "%.*s", (int)(s - spec), spec);
    else snprintf(out, PATHN, "%s", spec);
}

typedef struct { int t, type, nf; char names[600]; } Tgt;
static Tgt tg[4096]; static int ntg;

static void add_tgt(int t, int type, const char *name, int notfound) {
    int i;
    for (i = 0; i < ntg; i++) if (tg[i].t == t) break;
    if (i == ntg) {
        if (ntg == 4096) { fprintf(stderr, "too many targets\n"); exit(2); }
        ntg++; tg[i].t = t; tg[i].type = 1; tg[i].nf = 0; tg[i].names[0] = 0;
    }
    if (!type) tg[i].type = 0;
    if (notfound) tg[i].nf = 1;
    size_t l = strlen(tg[i].names);
    if (l + strlen(name) + 2 < sizeof tg[i].names) snprintf(tg[i].names + l, sizeof tg[i].names - l, "%s%s", l ? "," : "", name);
}

static void by_name(int t, const char *name, int type) {
    int hops[64], nh = 0;
    Found r;
    if (!find_name(t, name, 0, hops, &nh, &r)) { n_notfound++; add_tgt(t, type, name, 1); return; }
    add_tgt(r.file, type || r.type, name, 0);
}

static void whole(int t, int type, const char *name) {
    if (pure_barrel(t)) n_wholebarrel++;
    add_tgt(t, type, name, 0);
}

int main(int argc, char **argv) {
    if (argc != 8) { fprintf(stderr, "usage: ROOT LEDGER GUI CENSUS PKG_JQ PORT_REPO OUT_DIR\n"); return 2; }
    root = argv[1];
    repo = argv[6];
    const char *out = argv[7];
    excluded_f = out_open(out, "needs-excluded.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    for (int i = 0; i < nfiles; i++) {
        long n;
        char *s = slurp(files[i].path, &n);
        for (long k = 0; k < n; k++) if (s[k] == '\n') files[i].lines++;
        free(s);
    }
    load_packages(argv[5]);
    load_ledger(argv[2]);
    gclass = calloc((size_t)nfiles, sizeof *gclass); garea = calloc((size_t)nfiles, sizeof *garea);
    incensus = calloc((size_t)nfiles, sizeof *incensus); where_cache = calloc((size_t)nfiles, sizeof *where_cache);
    load_tables(argv[3], argv[4]);
    syms = calloc((size_t)nfiles, sizeof *syms);
    unres = out_open(out, "needs-unres.tsv");
    strf = NULL;
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    fclose(unres);

    FILE *nf = out_open(out, "needs.tsv"), *ef = out_open(out, "gui-edges.tsv");
    fprintf(nf, "area\tclass\tpath\tspecifier\ttarget\twhere\tkind\tnames\tnote\ttarget_lines\n");
    long nrow = 0, nunres = 0, nstmt = 0, nnocensus = 0, nasset = 0;
    static const char *W[] = { "PORTED", "SKELETON", "LEDGER-MISSING-FILE", "GUI-LOGIC", "GUI-SCREEN", "GUI-OTHER", "OUTSIDE-LEDGER", "EXTERNAL", "UNRESOLVED" };
    long cnt[9][2] = { { 0 } };
    for (int c = 0; c < ncalls; c++) {
        Call *k = &calls[c];
        int f = k->from;
        if (!gclass[f] || !strcmp(gclass[f], "TEST")) continue;
        int wanted = !strcmp(gclass[f], "SCREEN") || !strcmp(gclass[f], "LOGIC");
        /* the names this statement added: up to the next call of the same file */
        int ni = syms[f].ni, nx = syms[f].nx;
        if (c + 1 < ncalls && calls[c + 1].from == f) { ni = calls[c + 1].ni; nx = calls[c + 1].nx; }
        ntg = 0;
        int stype = k->kind == 't';
        if (k->t >= 0) {
            for (int j = k->ni; j < ni; j++) {
                Imp *m = &syms[f].i[j];
                if (!strcmp(m->name, "*")) whole(m->target, m->type, "*");
                else if (!*m->name) whole(m->target, 0, "(side effect)");
                else by_name(m->target, m->name, m->type);
            }
            for (int j = k->nx; j < nx; j++) {
                Xp *x = &syms[f].x[j];
                if (x->target != k->t) continue;
                if (!x->orig) whole(x->target, x->type, "*");
                else by_name(x->target, x->orig, x->type);
            }
            if (!ntg) add_tgt(k->t, stype, "(no names)", 0);
        }
        for (int j = 0; j < ntg; j++) {
            int t = tg[j].t;
            fprintf(ef, "%s\t%s\t%s\t%s\t%ld\t%s\n", files[f].path, files[t].path, tg[j].type ? "type" : "value",
                    where_of(t), files[t].lines, gclass[t] ? gclass[t] : "-");
        }
        if (!wanted) continue;
        nstmt++;
        if (k->t >= 0) {
            for (int j = 0; j < ntg; j++) {
                int t = tg[j].t;
                const char *w = where_of(t), *note = "";
                if (!strcmp(w, "OUTSIDE-LEDGER") && !incensus[t]) { note = "not-in-census"; nnocensus++; }
                if (!strcmp(w, "GUI-OTHER")) note = gclass[t];
                if (tg[j].nf) note = "name-not-found";
                fprintf(nf, "%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%ld\n", garea[f], gclass[f], files[f].path, k->spec, files[t].path, w,
                        tg[j].type ? "type" : "value", tg[j].names, note, files[t].lines);
                for (int q = 0; q < 9; q++) if (!strcmp(W[q], w)) cnt[q][tg[j].type]++;
                nrow++;
            }
        } else {
            char a[PATHN * 2], pn[PATHN];
            const char *w, *target = "-", *note = "";
            const char *s = k->spec;
            int local = s[0] == '.' || s[0] == '#' || starts(s, "@/") || starts(s, "~/") || starts(s, "@zcode/");
            if (local && asset_of(f, s, a)) {
                w = gui_package(a) ? "GUI-OTHER" : "OUTSIDE-LEDGER";
                target = a; note = "asset"; nasset++;
            } else if (local) { w = "UNRESOLVED"; nunres++; }
            else { w = "EXTERNAL"; package_name(s, pn); target = pn; }
            fprintf(nf, "%s\t%s\t%s\t%s\t%s\t%s\t%s\t-\t%s\t0\n", garea[f], gclass[f], files[f].path, s, target, w, stype ? "type" : "value", note);
            for (int q = 0; q < 9; q++) if (!strcmp(W[q], w)) cnt[q][stype]++;
            nrow++;
        }
    }
    fclose(nf);
    fclose(ef);
    printf("source files walked %d, ledger rows %d\n", nfiles, nrows);
    printf("import statements of SCREEN and LOGIC files %ld, rows %ld\n", nstmt, nrow);
    printf("where\tvalue\ttype\n");
    for (int q = 0; q < 9; q++) printf("%s\t%ld\t%ld\n", W[q], cnt[q][0], cnt[q][1]);
    printf("UNRESOLVED share %ld of %ld rows = %.4f\n", nunres, nrow, (double)nunres / (double)nrow);
    printf("asset rows %ld, not-in-census rows %ld, name-not-found %ld, whole-barrel imports %ld, one-line rust files that are no skeleton (lookups) %ld\n",
           nasset, nnocensus, n_notfound, n_wholebarrel, n_oneline_other);
    return 0;
}
