/* The port queue of the rest of the ledger (lane t24, run 6).
 *   tcc -Wall -Werror -run queue_rest.c ORIGINAL_ROOT LEDGER JQ PORT_ROOT REPLACEMENTS_TSV \
 *       EXTERNALS_TSV SERVICE_QUEUE_TSV OUT_DIR COMMIT
 * Writes OUT_DIR/PORT-QUEUE-REST.tsv, PORT-QUEUE-REST.md, REMAINING.md, work/unresolved-rest.tsv. */
#define NO_SHEETS_MAIN
#include "sheets5.c"

typedef struct {
    int f, row, svc, skel, wall, ready, importers, layer, scc, sccn, lines, cases, exports;
    const char *crate;
    char dir[96];
    Set same, svcw, oth, norow, mod, nj, js, typed;
    int nwait;
    int *dep; int ndep, cdep;   /* skeleton files imported, any crate */
    Set tests;
    World W;
} R;
static R *Q; static int nq_, cq_;
static int *of_file;            /* file -> index in Q, or -1 */

static int rust_lines(const char *rp) {
    char full[PATHN];
    static char line[65536];
    snprintf(full, sizeof full, "%s/%s", port_root, rp);
    FILE *f = fopen(full, "r");
    if (!f) return -1;
    int n = 0;
    while (fgets(line, sizeof line, f)) n += !!strchr(line, '\n') || feof(f);
    fclose(f);
    return n;
}
static void dir_of(const char *p, int levels, char *out, size_t cap) {
    const char *s = strstr(p, "/src/");
    s = s ? s + 5 : p;
    const char *e = s;
    for (int i = 0; i < levels; i++) { const char *t = strchr(e + (i > 0), '/'); if (!t) break; e = t; }
    if (e == s) snprintf(out, cap, "(top)"); else snprintf(out, cap, "%.*s", (int)(e - s), s);
}
static int has(const Set *s, const char *k) { for (int i = 0; i < s->n; i++) if (!strcmp(s->e[i].s, k)) return 1; return 0; }
static int is_wall(const char *rp) {
    if (!starts(rp, "crates/zc-cli/src/")) return 0;
    const char *b = strrchr(rp, '/') + 1;
    return starts(b, "tui_");
}
/* verdicts of replacements.tsv: module in column 1, verdict in column 4 */
typedef struct { char *mod, *verdict; } V;
static V *ver; static int nver, cver;
static Set externals_held;
static void load_verdicts(const char *repl, const char *ext) {
    static char line[65536];
    char *c[5];
    FILE *f = fopen(repl, "r");
    if (!f) { perror(repl); exit(2); }
    for (int first = 1; fgets(line, sizeof line, f); first = 0) {
        if (first) continue;
        cut_tabs(line, c, 5);
        GROW(ver, nver, cver); ver[nver].mod = strdup(c[0]); ver[nver++].verdict = strdup(c[3]);
    }
    fclose(f);
    f = fopen(ext, "r");
    if (!f) { perror(ext); exit(2); }
    for (int first = 1; fgets(line, sizeof line, f); first = 0) {
        if (first) continue;
        cut_tabs(line, c, 2);
        set_add(&externals_held, c[0], 1);
    }
    fclose(f);
}
static const char *verdict_of(const char *mod) {
    for (int i = 0; i < nver; i++) if (!strcmp(ver[i].mod, mod)) return ver[i].verdict;
    return NULL;
}
static const char *crate_of_file(int g) { return rows[files[g].ledger].f[3]; }

static void waits_of(R *q) {
    int f = q->f;
    Deps D; deps_of(f, &D);
    for (int k = 0; k < D.n; k++) {
        int g = D.d[k].file;
        if (g == f) continue;
        int type = 1;
        for (int n = 0; n < D.d[k].names.n; n++) if (!starts(D.d[k].names.e[n].s, "type ")) type = 0;
        const char *p = files[g].path;
        Set *s;
        if (files[g].ledger < 0) s = &q->norow;
        else {
            const char *rp = rows[files[g].ledger].f[12];
            if (!*rp) { set_add(&q->js, p, 1); continue; }
            if (of_file[g] < 0 || !Q[of_file[g]].skel) continue;
            s = !strcmp(crate_of_file(g), q->crate) ? &q->same : !strcmp(crate_of_file(g), "zc-services") ? &q->svcw : &q->oth;
            GROW(q->dep, q->ndep, q->cdep); q->dep[q->ndep++] = g;
        }
        set_add(s, p, 1);
        if (type) set_add(&q->typed, p, 1);
    }
    Outside o; load_tokens(f); free(impmask); impmask = calloc((size_t)ntk + 1, 1); outside_of(&o);
    world_of(&o, &q->W);
    for (int k = 0; k < o.n; k++) {
        const char *v = verdict_of(o.x[k].mod);
        if (!v || !strcmp(v, "UNASSIGNED")) set_add(&q->nj, o.x[k].mod, 1);
        else if (!strcmp(v, "NONE FOUND") || !strcmp(v, "PARTLY")) set_add(&q->mod, o.x[k].mod, 1);
        else continue;
        if (o.x[k].type_only) set_add(&q->typed, o.x[k].mod, 1);
    }
    q->nwait = q->same.n + q->svcw.n + q->oth.n + q->norow.n + q->mod.n;
}
static void exports_of(R *q) {
    Decls *X = decls_of(q->f);
    Set names = { 0 };
    for (int k = 0; k < X->n; k++) if (X->d[k].exported) set_add(&names, X->d[k].name, 1);
    for (int k = 0; k < X->nr; k++) if (!X->r[k].star) set_add(&names, X->r[k].name, 1);
    q->exports = names.n;
}
/* the import statements of f that made a wait: prints them and notes which waits have a line */
static void hit_line(FILE *o, R *q, int line, const char *spec, const char *what, const char *target, Set *seen) {
    if (!has(&q->same, target) && !has(&q->svcw, target) && !has(&q->oth, target) && !has(&q->norow, target) && !has(&q->mod, target)) return;
    set_add(seen, target, 1);
    if (o) fprintf(o, "  - %s:%d: %.60s from '%.80s' -> %s\n", files[q->f].path, line, what, spec, target);
}
static void import_lines(FILE *o, R *q, Set *seen) {
    static Item it[4096];
    int f = q->f;
    load_tokens(f);
    for (int i = 0; i < ntk; i++) {
        if (!str(i)) continue;
        int from = is(i - 1, "from"), call = is(i - 1, "(") && (is(i - 2, "import") || is(i - 2, "require")), bare = is(i - 1, "import");
        if (!from && !call && !bare) continue;
        const char *spec = tk[i].s;
        char mod[PATHN];
        if (external_name(spec, mod, sizeof mod)) { hit_line(o, q, tl[i], spec, call ? "(call)" : "import", mod, seen); continue; }
        int t = resolve_spec(f, spec, 's');
        if (t < 0) continue;
        if (call || bare) {
            hit_line(o, q, tl[i], spec, "(whole module)", files[t].path, seen);
            /* members taken from a dynamic import */
            for (int k = 0; k < syms[f].ni; k++) if (syms[f].i[k].target == t && strcmp(syms[f].i[k].name, "*") && *syms[f].i[k].name)
                hit_line(o, q, tl[i], spec, syms[f].i[k].name, files[defining(t, syms[f].i[k].name)].path, seen);
            continue;
        }
        int b = i - 1;
        while (b >= 0 && !is(b, "import") && !is(b, "export")) b--;
        if (b < 0) continue;
        for (int j = b + 1; j < i - 1; j++) {
            if (is(j, "*")) {
                if (is(j + 1, "as") && is(b, "import")) {
                    const char *ns = tk[j + 2].s;
                    int any = 0;
                    for (int m = 0; m + 2 < ntk; m++) if (ident(m) && !is(m - 1, ".") && !strcmp(tk[m].s, ns) && is(m + 1, ".") && ident(m + 2)) {
                        any = 1;
                        int g = defining(t, tk[m + 2].s);
                        if (!has(seen, files[g].path)) hit_line(o, q, tl[i], spec, tk[m + 2].s, files[g].path, seen);
                    }
                    if (!any) hit_line(o, q, tl[i], spec, "* as", files[t].path, seen);
                    j += 2;
                } else hit_line(o, q, tl[i], spec, "*", files[t].path, seen);
            } else if (is(j, "{")) {
                int n; j = braces(j, it, &n, 4096) - 1;
                for (int k = 0; k < n; k++) hit_line(o, q, tl[i], spec, it[k].a, files[defining(t, it[k].a)].path, seen);
            } else if (ident(j) && is(b, "import") && !is(j, "type")) hit_line(o, q, tl[i], spec, "default", files[defining(t, "default")].path, seen);
        }
    }
}

static int cmprow(const void *a, const void *b) {
    const R *x = &Q[*(const int *)a], *y = &Q[*(const int *)b];
    int r = strcmp(x->crate, y->crate);
    if (r) return r;
    if (x->layer != y->layer) return x->layer - y->layer;
    if (x->importers != y->importers) return y->importers - x->importers;
    return strcmp(files[x->f].path, files[y->f].path);
}
static int cmppath(const void *a, const void *b) { return strcmp(files[Q[*(const int *)a].f].path, files[Q[*(const int *)b].f].path); }
static int cmplines(const void *a, const void *b) {
    const R *x = &Q[*(const int *)a], *y = &Q[*(const int *)b];
    if (x->lines != y->lines) return y->lines - x->lines;
    return cmppath(a, b);
}
static void typed_list(FILE *o, R *q, Set *s) {
    set_sort(s);
    fprintf(o, "\t%d\t", s->n);
    for (int i = 0; i < s->n; i++) fprintf(o, "%s%s%s", i ? "; " : "", s->e[i].s, has(&q->typed, s->e[i].s) ? " (type)" : "");
}

/* a group of the .md: a crate, or a crate and a directory */
static int in_group(const R *q, const char *crate, const char *dir) { return !strcmp(q->crate, crate) && (!dir || !strcmp(q->dir, dir)); }
static void heaviest(FILE *md, const int *ix, int n, const char *crate, const char *dir) {
    Blk *b = NULL; int nb = 0, cb = 0;
    for (int p = 0; p < n; p++) {
        R *q = &Q[ix[p]];
        if (!in_group(q, crate, dir) || q->wall) continue;
        Set *S[5] = { &q->same, &q->svcw, &q->oth, &q->norow, &q->mod };
        for (int s = 0; s < 5; s++) for (int k = 0; k < S[s]->n; k++) {
            int i;
            for (i = 0; i < nb; i++) if (!strcmp(b[i].key, S[s]->e[k].s)) break;
            if (i == nb) { GROW(b, nb, cb); memset(&b[nb], 0, sizeof *b); b[nb].key = S[s]->e[k].s; b[nb++].kind = s; }
            if (q->nwait == 1) { b[i].falone++; b[i].lalone += q->lines; } else { b[i].fwith++; b[i].lwith += q->lines; }
        }
    }
    if (nb) qsort(b, (size_t)nb, sizeof *b, cmpblk);
    static const char *K[5] = { "same-crate skeleton", "services skeleton", "other-crate skeleton", "no ledger row", "module" };
    if (!nb) { fprintf(md, "\nNothing waits.\n"); return; }
    fprintf(md, "\n| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |\n|---|---|---|---|---|---|\n");
    for (int i = 0; i < nb && i < 10; i++) fprintf(md, "| %s | %s | %d | %ld | %d | %ld |\n", b[i].key, K[b[i].kind], b[i].falone + b[i].fwith, b[i].lalone + b[i].lwith, b[i].falone, b[i].lalone);
    free(b);
}
typedef struct { char crate[32], dir[96]; int files, ready, wall; long lines, rlines, wlines; } G;
static G *gs; static int ng, cg;
static G *group(const char *crate, const char *dir) {
    for (int i = 0; i < ng; i++) if (!strcmp(gs[i].crate, crate) && !strcmp(gs[i].dir, dir)) return &gs[i];
    GROW(gs, ng, cg);
    G *g = &gs[ng++];
    memset(g, 0, sizeof *g);
    snprintf(g->crate, sizeof g->crate, "%s", crate); snprintf(g->dir, sizeof g->dir, "%s", dir);
    return g;
}
static void gadd(const char *crate, const char *dir, int lines, int ready, int wall) {
    G *g = group(crate, dir);
    g->files++; g->lines += lines; g->ready += ready; if (ready) g->rlines += lines; g->wall += wall; if (wall) g->wlines += lines;
}
static int cmpg(const void *a, const void *b) {
    const G *x = a, *y = b;
    int r = strcmp(x->crate, y->crate);
    if (r) return r;
    if (x->lines != y->lines) return x->lines < y->lines ? 1 : -1;
    return strcmp(x->dir, y->dir);
}

/* Rust files under crates/ of at most one line */
static char **small; static int nsmall, csmall;
static void walk_rs(const char *rel) {
    char full[PATHN];
    snprintf(full, sizeof full, "%s/%s", port_root, rel);
    DIR *d = opendir(full);
    if (!d) return;
    struct dirent *e;
    while ((e = readdir(d))) {
        if (e->d_name[0] == '.' || !strcmp(e->d_name, "target")) continue;
        char sub[PATHN], sf_[PATHN];
        snprintf(sub, sizeof sub, "%s/%s", rel, e->d_name);
        snprintf(sf_, sizeof sf_, "%s/%s", port_root, sub);
        struct stat st;
        if (stat(sf_, &st)) continue;
        if (S_ISDIR(st.st_mode)) walk_rs(sub);
        else if (ends(e->d_name, ".rs") && rust_lines(sub) <= 1) { GROW(small, nsmall, csmall); small[nsmall++] = strdup(sub); }
    }
    closedir(d);
}
static int cmpstr(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }

/* sheets in the form of run 5 for three directories of zc-bootstrap, the skeletons alone.
 * sheet_body.h is cut out of sheets5.c by sheet_body.awk; its variable names are sheets5.c's. */
static void write_sheets(const char *out, const int *ix, int nix, int ntests, const int *tests, const Deps *tdeps, const int *tcases) {
    static const char *TOP[3] = { "app", "zcode-protocol", "zcode-protocol-v4" };
    char sheetdir[PATHN], mappath[PATHN];
    snprintf(sheetdir, sizeof sheetdir, "%s/sheets-bootstrap", out); ensure_dir(sheetdir);
    snprintf(mappath, sizeof mappath, "%s/lanes/t24/tools/replacements-map.tsv", port_root);
    load_map(mappath);
    pf = calloc((size_t)nfiles, sizeof *pf);
    for (int d = 0; d < 3; d++) {
        Node node_, *N = &node_;
        memset(N, 0, sizeof *N);
        for (int p = 0; p < nix; p++) {
            R *q = &Q[ix[p]];
            char top[96]; dir_of(files[q->f].path, 1, top, sizeof top);
            if (strcmp(q->crate, "zc-bootstrap") || strcmp(top, TOP[d])) continue;
            GROW(N->f, N->n, N->c); N->f[N->n++] = q->f;
        }
        Deps *D = calloc((size_t)N->n + 1, sizeof *D);
        Outside *O = calloc((size_t)N->n + 1, sizeof *O);
        World *W = calloc((size_t)N->n + 1, sizeof *W);
        int *ord = calloc((size_t)N->n + 1, sizeof *ord), *done = calloc((size_t)N->n + 1, sizeof *done);
        Set skel = { 0 }, mods = { 0 };
        int nready = 0; long rlines = 0;
        for (int i = 0; i < N->n; i++) {
            R *q = &Q[of_file[N->f[i]]];
            deps_of(N->f[i], &D[i]);
            load_tokens(N->f[i]);
            free(impmask); impmask = NULL;
            outside_of(&O[i]);
            W[i] = q->W;
            N->lines += q->lines;
            if (q->ready) { nready++; rlines += q->lines; }
            Set *S[3] = { &q->same, &q->svcw, &q->oth };
            for (int s = 0; s < 3; s++) for (int k = 0; k < S[s]->n; k++) {
                int g = find_file(S[s]->e[k].s), own = 0;
                for (int j = 0; j < N->n; j++) own |= N->f[j] == g;
                if (!own) set_add(&skel, S[s]->e[k].s, 1);
            }
            for (int k = 0; k < q->mod.n; k++) set_add(&mods, q->mod.e[k].s, 1);
        }
        /* port order: a file after the files of this directory that it imports */
        for (int step = 0; step < N->n; step++) {
            int best = -1, bestun = 1 << 30;
            for (int i = 0; i < N->n; i++) {
                if (done[i]) continue;
                int un = 0;
                for (int k = 0; k < D[i].n; k++) for (int j = 0; j < N->n; j++)
                    if (j != i && !done[j] && D[i].d[k].file == N->f[j]) un++;
                if (un < bestun) { bestun = un; best = i; }
            }
            done[best] = 1; ord[step] = best;
        }
        char name[300];
        snprintf(name, sizeof name, "%s.md", TOP[d]);
        FILE *o = out_open(sheetdir, name);
        fprintf(o, "# Port sheet: zc-bootstrap %s (the skeletons)\n\n", TOP[d]);
        fprintf(o, "Written by lanes/t24/tools/queue_rest.c (sections (a) to (e) by the code of sheets5.c); paths of the original are relative to its root. Module verdicts: lanes/t24/tools/replacements-map.tsv, by NAMES (run 4); UNASSIGNED = not judged.\n\n");
        fprintf(o, "- Skeleton files: %d, lines: %ld; READY: %d files, %ld lines.\n", N->n, N->lines, nready, rlines);
        fprintf(o, "- Skeletons outside this directory that its files wait on: %d", skel.n);
        if (skel.n) { fprintf(o, " ("); set_print(o, &skel, 0, 60); fprintf(o, ")"); }
        fprintf(o, ".\n- Modules NONE FOUND or PARTLY that they wait on: %d", mods.n);
        if (mods.n) { fprintf(o, " ("); set_print(o, &mods, 0, 40); fprintf(o, ")"); }
        fprintf(o, ".\n\n## Queue order (PORT-QUEUE-REST.tsv: ledger layer, importers, path)\n\n");
        for (int i = 0, s = 0; i < N->n; i++) {
            R *q = &Q[of_file[N->f[i]]];
            fprintf(o, "%d. %s (layer %d, %s)", ++s, files[q->f].path, q->layer, q->ready ? "READY" : "waits");
            if (q->sccn > 1) fprintf(o, " (circle scc %d: ported as one step)", q->scc);
            fprintf(o, "\n");
        }
        fprintf(o, "\n## The files, each after the files of this directory that it imports\n");
#include "sheet_body.h"
        fclose(o);
        printf("sheet %s: files %d lines %ld ready %d\n", TOP[d], N->n, N->lines, nready);
    }
}

static int *seenv;
static void reach(int x, int **rev, int *nrev, int *files_, long *lines_) {
    int *stack = calloc((size_t)nq_ + 1, sizeof *stack), top = 0;
    memset(seenv, 0, (size_t)nq_ * sizeof *seenv);
    seenv[x] = 1; stack[top++] = x;
    *files_ = 0; *lines_ = 0;
    while (top) {
        int y = stack[--top];
        for (int k = 0; k < nrev[y]; k++) {
            int z = rev[y][k];
            if (seenv[z]) continue;
            seenv[z] = 1; stack[top++] = z; (*files_)++; *lines_ += Q[z].lines;
        }
    }
    free(stack);
}
typedef struct { int x, files; long lines; } Cp;
static int cmpcp(const void *a, const void *b) {
    const Cp *x = a, *y = b;
    if (x->lines != y->lines) return x->lines < y->lines ? 1 : -1;
    if (x->files != y->files) return y->files - x->files;
    return strcmp(files[Q[x->x].f].path, files[Q[y->x].f].path);
}

int main(int argc, char **argv) {
    if (argc != 10) { fprintf(stderr, "usage: ROOT LEDGER JQ PORT REPLACEMENTS EXTERNALS SERVICE_QUEUE OUT COMMIT\n"); return 2; }
    root = argv[1]; port_root = argv[4];
    const char *out = argv[8], *commit = argv[9];
    char work[PATHN];
    ensure_dir(out);
    snprintf(work, sizeof work, "%s/work", out); ensure_dir(work);
    excluded_f = out_open(work, "excluded-dirs-rest.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    for (int i = 0; i < nfiles; i++) {
        long n; char *s = slurp(files[i].path, &n);
        for (long k = 0; k < n; k++) if (s[k] == '\n') files[i].lines++;
        free(s);
    }
    load_packages(argv[3]);
    load_ledger(argv[2]);
    banned_init();
    syms = calloc((size_t)nfiles, sizeof *syms);
    decls = calloc((size_t)nfiles, sizeof *decls);
    unres = out_open(work, "unresolved-rest.tsv");
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    load_verdicts(argv[5], argv[6]);

    /* the state of the port, taken once */
    of_file = calloc((size_t)nfiles, sizeof *of_file);
    for (int i = 0; i < nfiles; i++) of_file[i] = -1;
    int nwith = 0, nskel = 0, nskel_svc = 0, nabsent = 0, nrow_nofile = 0;
    long lskel = 0, lskel_ledger = 0, lrest_ledger = 0;
    for (int r = 0; r < nrows; r++) {
        const char *rp = rows[r].f[12];
        if (!*rp) continue;
        nwith++;
        int n = rust_lines(rp);
        if (n < 0) nabsent++;
        if (n > 1) continue;
        if (rows[r].file < 0) { nrow_nofile++; fprintf(stderr, "skeleton row without a file of the original: %s\n", rows[r].f[11]); continue; }
        int f = rows[r].file;
        GROW(Q, nq_, cq_);
        R *q = &Q[nq_];
        memset(q, 0, sizeof *q);
        q->f = f; q->row = r; q->skel = 1; q->crate = rows[r].f[3];
        q->svc = !strcmp(q->crate, "zc-services");
        q->layer = atoi(rows[r].f[7]); q->scc = atoi(rows[r].f[5]); q->sccn = atoi(rows[r].f[6]);
        q->lines = files[f].lines; q->wall = is_wall(rp);
        dir_of(files[f].path, !strcmp(q->crate, "zc-bootstrap") ? 2 : 1, q->dir, sizeof q->dir);
        of_file[f] = nq_++;
        nskel++; lskel += q->lines; lskel_ledger += atol(rows[r].f[4]);
        if (q->svc) nskel_svc++; else lrest_ledger += atol(rows[r].f[4]);
    }
    for (int i = 0; i < nq_; i++) waits_of(&Q[i]);
    for (int i = 0; i < nq_; i++) Q[i].ready = !Q[i].nwait && !Q[i].wall;
    for (int i = 0; i < nq_; i++) for (int k = 0; k < Q[i].ndep; k++) {
        R *t = &Q[of_file[Q[i].dep[k]]];
        if (!strcmp(t->crate, Q[i].crate)) t->importers++;
    }

    /* test cases, as run 5 counted them: a test counts when it imports a name the file defines */
    int ntests = 0, ncasef = 0;
    int *tests = calloc((size_t)nfiles, sizeof *tests), *tcases = calloc((size_t)nfiles, sizeof *tcases);
    Deps *tdeps = calloc((size_t)nfiles, sizeof *tdeps);
    for (int t = 0; t < nfiles; t++) {
        if (!is_test(files[t].path)) continue;
        int e = ntests++;
        tests[e] = t;
        deps_of(t, &tdeps[e]);
        tcases[e] = count_cases(t);
        for (int k = 0; k < tdeps[e].n; k++) {
            int x = of_file[tdeps[e].d[k].file];
            if (x < 0) continue;
            Q[x].cases += tcases[e];
            set_add(&Q[x].tests, files[t].path, 1);
        }
    }
    int *ix = calloc((size_t)nq_ + 1, sizeof *ix), n = 0;
    for (int i = 0; i < nq_; i++) if (!Q[i].svc) { ix[n++] = i; exports_of(&Q[i]); ncasef += Q[i].cases > 0; }
    qsort(ix, (size_t)n, sizeof *ix, cmprow);

    /* control: every wait of every row has an import line that made it */
    int nwaits_all = 0, nnoline = 0;
    FILE *nl = out_open(work, "waits-without-line.tsv");
    for (int p = 0; p < n; p++) {
        R *q = &Q[ix[p]];
        Set seen = { 0 };
        import_lines(NULL, q, &seen);
        Set *S[5] = { &q->same, &q->svcw, &q->oth, &q->norow, &q->mod };
        for (int s = 0; s < 5; s++) for (int k = 0; k < S[s]->n; k++) {
            nwaits_all++;
            if (!has(&seen, S[s]->e[k].s)) { nnoline++; fprintf(nl, "%s\t%s\n", files[q->f].path, S[s]->e[k].s); }
        }
    }
    fclose(nl);

    /* ---- the table ---- */
    FILE *o = out_open(out, "PORT-QUEUE-REST.tsv");
    fprintf(o, "crate\tdirectory\tpos\tid\tpath\trust_file\tlines\tledger_layer\timporters\tcomponent\tflag\tn_same_crate\twaits_same_crate\tn_services\twaits_services\tn_other_crate\twaits_other_crate\tn_no_row\twaits_no_row\tn_outside\twaits_outside\tn_not_judged\tnot_judged\twall\tready\ttest_cases\ttest_files\texported_names\tfs\tnet\tchild\tdb\n");
    for (int p = 0; p < n; p++) {
        R *q = &Q[ix[p]];
        Row *r = &rows[q->row];
        char comp[64] = "-";
        if (q->sccn > 1) snprintf(comp, sizeof comp, "CIRCLE scc %d, %d files: one step", q->scc, q->sccn);
        fprintf(o, "%s\t%s\t%d\t%s\t%s\t%s\t%d\t%d\t%d\t%s\t%s", q->crate, q->dir, p + 1, r->f[0], files[q->f].path, r->f[12], q->lines, q->layer, q->importers, comp, *r->f[2] ? r->f[2] : "-");
        typed_list(o, q, &q->same); typed_list(o, q, &q->svcw); typed_list(o, q, &q->oth); typed_list(o, q, &q->norow); typed_list(o, q, &q->mod); typed_list(o, q, &q->nj);
        fprintf(o, "\t%s\t%s\t%d\t", q->wall ? "yes" : "no", q->ready ? "yes" : "no", q->cases);
        set_sort(&q->tests);
        for (int k = 0; k < q->tests.n; k++) fprintf(o, "%s%s", k ? "; " : "", q->tests.e[k].s);
        fprintf(o, "\t%d\t%d\t%d\t%d\t%d\n", q->exports, q->W.n[W_FS], q->W.n[W_NET], q->W.n[W_PROC], q->W.n[W_DB]);
    }
    fclose(o);

    /* ---- the .md ---- */
    long ltot = 0, lready = 0, lwall = 0, kl[5] = { 0 }; int nready = 0, nwall = 0, kn[5] = { 0 }, typeonly = 0, typemodonly = 0, njrows = 0, njs = 0;
    Set njm = { 0 };
    static const char *CR[8]; int ncr = 0;
    for (int p = 0; p < n; p++) {
        R *q = &Q[ix[p]];
        if (!ncr || strcmp(CR[ncr - 1], q->crate)) CR[ncr++] = q->crate;
        ltot += q->lines;
        if (q->ready) { nready++; lready += q->lines; }
        if (q->wall) { nwall++; lwall += q->lines; }
        Set *S[5] = { &q->same, &q->svcw, &q->oth, &q->norow, &q->mod };
        int allt = 1;
        for (int s = 0; s < 5; s++) {
            if (S[s]->n && !q->wall) { kn[s]++; kl[s] += q->lines; }
            for (int k = 0; k < S[s]->n; k++) if (!has(&q->typed, S[s]->e[k].s)) allt = 0;
        }
        if (q->nwait && allt && !q->wall) typeonly++;
        if (q->nwait && q->nwait == q->mod.n && !q->wall) { int a = 1; for (int k = 0; k < q->mod.n; k++) a &= has(&q->typed, q->mod.e[k].s); typemodonly += a; }
        if (q->nj.n) njrows++;
        for (int k = 0; k < q->nj.n; k++) set_add(&njm, q->nj.e[k].s, 1);
        njs += q->js.n > 0;
    }
    FILE *md = out_open(out, "PORT-QUEUE-REST.md");
    fprintf(md, "# The port queue of the rest of the ledger (outside zc-services)\n\n");
    fprintf(md, "Written by lanes/t24/tools/queue_rest.c (command in lanes/t24/STATUS.md). The queue: lanes/t24/PORT-QUEUE-REST.tsv. State of the port taken once per run, at commit %s (working tree). Paths of the original are relative to its root.\n\n", commit);
    fprintf(md, "- Ledger rows with a Rust file: %d; skeletons (Rust file of at most one line): %d, %ld lines (newline count of the original; %ld by the ledger's column 5). Of them zc-services: %d; rows of this queue: %d, %ld lines (%ld by column 5). Rows whose Rust file is absent: %d; skeleton rows with no file of the original: %d.\n", nwith, nskel, lskel, lskel_ledger, nskel_svc, n, ltot, lrest_ledger, nabsent, nrow_nofile);
    fprintf(md, "- READY (waits on nothing, not WALL): %d files, %ld lines. WALL (crates/zc-cli/src/tui_*, not portable until the owner decides, never READY): %d files, %ld lines.\n", nready, lready, nwall, lwall);
    fprintf(md, "- Order: crate, ledger layer (column 8), number of skeletons of the same crate that import the file (most first), path.\n");
    fprintf(md, "- Waits: (1) skeletons of the same crate, (2) skeletons of zc-services and of other crates, (3) files in no ledger row, (4) outside modules NONE FOUND or PARTLY (lanes/t24/replacements.tsv, verdicts by NAMES, run 4). Found by this tool's resolver (imports followed through re-exports to the declaring file). Type imports count and are marked (type). A PARTLY module blocks every importer.\n");
    fprintf(md, "- Rows that are not READY and whose every wait is a type import: %d; of them waiting on type-only modules alone: %d.\n", typeonly, typemodonly);
    fprintf(md, "- NOT JUDGED (modules that replacements.tsv and externals.tsv do not hold; they count as NO wait): %d modules, imported by %d rows: ", njm.n, njrows);
    set_print(md, &njm, 1, 200);
    fprintf(md, ". A READY row that imports one of these still needs a stand-in judged.\n");
    { int rn = 0; long rl = 0; for (int p = 0; p < n; p++) if (Q[ix[p]].ready && Q[ix[p]].nj.n) { rn++; rl += Q[ix[p]].lines; }
      fprintf(md, "- READY rows that import a NOT JUDGED module: %d, %ld lines.\n", rn, rl); }
    fprintf(md, "- Rows that import a ledger file with no Rust file (class JS, stays JavaScript; not counted as a wait): %d.\n", njs);
    fprintf(md, "- Control: %d waits in all rows; %d of them have no import line found by the second pass (lanes/t24/work/waits-without-line.tsv).\n\n", nwaits_all, nnoline);
    fprintf(md, "| waits on (WALL files left out) | files | their lines |\n|---|---|---|\n");
    static const char *KN[5] = { "(1) a skeleton of the same crate", "(2a) a skeleton of zc-services", "(2b) a skeleton of another crate", "(3) a file with no ledger row", "(4) a module NONE FOUND or PARTLY" };
    for (int k = 0; k < 5; k++) fprintf(md, "| %s | %d | %ld |\n", KN[k], kn[k], kl[k]);

    for (int p = 0; p < n; p++) { R *q = &Q[ix[p]]; gadd(q->crate, q->dir, q->lines, q->ready, q->wall); }
    qsort(gs, (size_t)ng, sizeof *gs, cmpg);
    fprintf(md, "\n## By crate and directory\n\n| crate | directory | skeletons | lines | READY | READY lines | WALL | WALL lines |\n|---|---|---|---|---|---|---|---|\n");
    for (int c = 0; c < ncr; c++) {
        G sum; memset(&sum, 0, sizeof sum);
        for (int i = 0; i < ng; i++) if (!strcmp(gs[i].crate, CR[c])) {
            G *g = &gs[i];
            fprintf(md, "| %s | %s | %d | %ld | %d | %ld | %d | %ld |\n", g->crate, g->dir, g->files, g->lines, g->ready, g->rlines, g->wall, g->wlines);
            sum.files += g->files; sum.lines += g->lines; sum.ready += g->ready; sum.rlines += g->rlines; sum.wall += g->wall; sum.wlines += g->wlines;
        }
        fprintf(md, "| %s | ALL | %d | %ld | %d | %ld | %d | %ld |\n", CR[c], sum.files, sum.lines, sum.ready, sum.rlines, sum.wall, sum.wlines);
    }

    fprintf(md, "\n## What unblocks the most lines: the ten heaviest waits of each group\n\nRanked by the lines of the rows that wait on it DIRECTLY. ALONE: the row waits on nothing else. WALL files are left out.\n");
    for (int c = 0; c < ncr; c++) {
        fprintf(md, "\n### %s\n", CR[c]);
        heaviest(md, ix, n, CR[c], NULL);
        if (!strcmp(CR[c], "zc-bootstrap")) for (int i = 0; i < ng; i++) if (!strcmp(gs[i].crate, CR[c])) {
            fprintf(md, "\n### %s, directory %s\n", CR[c], gs[i].dir);
            heaviest(md, ix, n, CR[c], gs[i].dir);
        }
    }

    int *by = calloc((size_t)n + 1, sizeof *by);
    static const char *TOP[3] = { "app", "zcode-protocol", "zcode-protocol-v4" };
    for (int d = 0; d < 3; d++) {
        int m = 0;
        for (int p = 0; p < n; p++) {
            R *q = &Q[ix[p]];
            char top[96]; dir_of(files[q->f].path, 1, top, sizeof top);
            if (q->ready && !strcmp(q->crate, "zc-bootstrap") && !strcmp(top, TOP[d])) by[m++] = ix[p];
        }
        if (m) qsort(by, (size_t)m, sizeof *by, cmplines);
        fprintf(md, "\n## The first %d READY files by lines: zc-bootstrap %s (of %d READY)\n\n", m < 20 ? m : 20, TOP[d], m);
        fprintf(md, "| file | lines | layer | importers | test cases | not judged modules |\n|---|---|---|---|---|---|\n");
        for (int i = 0; i < m && i < 20; i++) {
            R *q = &Q[by[i]];
            fprintf(md, "| %s | %d | %d | %d | %d | ", files[q->f].path, q->lines, q->layer, q->importers, q->cases);
            set_sort(&q->nj);
            for (int k = 0; k < q->nj.n; k++) fprintf(md, "%s%s", k ? ", " : "", q->nj.e[k].s);
            fprintf(md, "%s |\n", q->nj.n ? "" : "-");
        }
    }

    /* circles of the ledger that hold a skeleton of this queue */
    fprintf(md, "\n## Circles (ledger column 6, more than one file) that hold a skeleton of this queue\n\nA circle is ported as one step. READY AS ONE STEP: every wait of its skeletons is another skeleton of the same circle, and none is WALL.\n");
    Set circ = { 0 };
    for (int p = 0; p < n; p++) if (Q[ix[p]].sccn > 1) { char k[32]; snprintf(k, sizeof k, "%08d", Q[ix[p]].scc); set_add(&circ, k, 1); }
    set_sort(&circ);
    int circ_ready = 0;
    for (int c = 0; c < circ.n; c++) {
        int scc = atoi(circ.e[c].s), ok = 1, members = 0, sk = 0; long l = 0;
        Set outside_ = { 0 };
        for (int r = 0; r < nrows; r++) {
            if (atoi(rows[r].f[5]) != scc) continue;
            members++;
            int x = rows[r].file >= 0 ? of_file[rows[r].file] : -1;
            if (x < 0) continue;
            R *q = &Q[x];
            sk++; l += q->lines;
            if (q->wall) ok = 0;
            Set *S[5] = { &q->same, &q->svcw, &q->oth, &q->norow, &q->mod };
            for (int s = 0; s < 5; s++) for (int k = 0; k < S[s]->n; k++) {
                int g = s < 4 ? find_file(S[s]->e[k].s) : -1;
                if (g < 0 || files[g].ledger < 0 || atoi(rows[files[g].ledger].f[5]) != scc) { ok = 0; set_add(&outside_, S[s]->e[k].s, 1); }
            }
        }
        circ_ready += ok;
        fprintf(md, "\n### scc %d: %d files, %d skeletons, %ld skeleton lines; %s", scc, members, sk, l, ok ? "READY AS ONE STEP" : outside_.n ? "waits from outside: " : "not READY: it holds a WALL file");
        if (!ok && outside_.n) fprintf(md, "%d", outside_.n);
        fprintf(md, "\n\n");
        for (int r = 0; r < nrows; r++) if (atoi(rows[r].f[5]) == scc)
            fprintf(md, "- %s (%s, %s)\n", rows[r].f[11], rows[r].f[3], rows[r].file >= 0 && of_file[rows[r].file] >= 0 ? "skeleton" : *rows[r].f[12] ? "ported" : "no Rust file");
    }
    fprintf(md, "\nCircles listed: %d; READY AS ONE STEP: %d.\n", circ.n, circ_ready);

    fprintf(md, "\n## Check: 10 rows, every 23rd by path, with the import lines that made their waits\n\n");
    for (int p = 0; p < n; p++) by[p] = ix[p];
    qsort(by, (size_t)n, sizeof *by, cmppath);
    for (int i = 0; i < 10 && i * 23 < n; i++) {
        R *q = &Q[by[i * 23]];
        Set seen = { 0 };
        fprintf(md, "- row %d by path: %s: waits %d, READY %s%s\n", i * 23 + 1, files[q->f].path, q->nwait, q->ready ? "yes" : "no", q->wall ? " (WALL)" : "");
        import_lines(md, q, &seen);
    }
    fclose(md);

    /* ---- REMAINING.md ---- */
    ng = 0;
    static char line[65536];
    int sq_rows = 0, sq_ported = 0, sq_missing = 0;
    int *svc_ready = calloc((size_t)nq_ + 1, sizeof *svc_ready), *svc_seen = calloc((size_t)nq_ + 1, sizeof *svc_seen);
    FILE *sq = fopen(argv[7], "r");
    if (!sq) { perror(argv[7]); return 2; }
    for (int first = 1; fgets(line, sizeof line, sq); first = 0) {
        if (first) continue;
        char *c[24];
        cut_tabs(line, c, 24);
        sq_rows++;
        int f = find_file(c[2]), x = f >= 0 ? of_file[f] : -1;
        if (x < 0) { sq_ported++; continue; }
        svc_seen[x] = 1; svc_ready[x] = !strcmp(c[17], "yes");
    }
    fclose(sq);
    for (int i = 0; i < nq_; i++) {
        if (Q[i].svc) { if (!svc_seen[i]) sq_missing++; Q[i].ready = svc_ready[i]; }
        char top[96];
        if (Q[i].svc) dir_of(files[Q[i].f].path, 1, top, sizeof top); else snprintf(top, sizeof top, "%s", Q[i].dir);
        gadd(Q[i].crate, top, Q[i].lines, Q[i].ready, Q[i].wall);
    }
    qsort(gs, (size_t)ng, sizeof *gs, cmpg);
    FILE *rm = out_open(out, "REMAINING.md");
    fprintf(rm, "# What is left of the ledger\n\nWritten by lanes/t24/tools/queue_rest.c at commit %s (working tree). Skeleton = Rust file of at most one line. Lines = newline count of the original. Ledger rows with a Rust file: %d; skeletons: %d.\n\n", commit, nwith, nskel);
    fprintf(rm, "READY of zc-services is run 5's column in PORT-QUEUE.tsv (%d rows; %d of them ported since; %d skeletons of today not in it, counted not READY); its module waits count VALUE imports only. READY of the other crates is PORT-QUEUE-REST.tsv; there type imports count.\n\n", sq_rows, sq_ported, sq_missing);
    fprintf(rm, "| crate | directory | skeleton files | lines | READY files | READY lines |\n|---|---|---|---|---|---|\n");
    G all; memset(&all, 0, sizeof all);
    for (int i = 0; i < ng;) {
        int j = i, small_n = 0;
        G sum, rest; memset(&sum, 0, sizeof sum); memset(&rest, 0, sizeof rest);
        for (; j < ng && !strcmp(gs[j].crate, gs[i].crate); j++) {
            G *g = &gs[j];
            sum.files += g->files; sum.lines += g->lines; sum.ready += g->ready; sum.rlines += g->rlines;
            if (g->lines >= 2000) fprintf(rm, "| %s | %s | %d | %ld | %d | %ld |\n", g->crate, g->dir, g->files, g->lines, g->ready, g->rlines);
            else { small_n++; rest.files += g->files; rest.lines += g->lines; rest.ready += g->ready; rest.rlines += g->rlines; }
        }
        if (small_n) fprintf(rm, "| %s | (%d %s under 2000 lines) | %d | %ld | %d | %ld |\n", gs[i].crate, small_n, small_n == 1 ? "directory" : "directories", rest.files, rest.lines, rest.ready, rest.rlines);
        fprintf(rm, "| %s | SUM | %d | %ld | %d | %ld |\n", gs[i].crate, sum.files, sum.lines, sum.ready, sum.rlines);
        all.files += sum.files; all.lines += sum.lines; all.ready += sum.ready; all.rlines += sum.rlines;
        i = j;
    }
    fprintf(rm, "| ALL | | %d | %ld | %d | %ld |\n", all.files, all.lines, all.ready, all.rlines);
    fprintf(rm, "\nOf these, WALL (crates/zc-cli/src/tui_*): %d files, %ld lines, never READY.\n", nwall, lwall);

    /* the critical path */
    int **rev = calloc((size_t)nq_ + 1, sizeof *rev), *nrev = calloc((size_t)nq_ + 1, sizeof *nrev), *crev = calloc((size_t)nq_ + 1, sizeof *crev);
    for (int i = 0; i < nq_; i++) for (int k = 0; k < Q[i].ndep; k++) {
        int t = of_file[Q[i].dep[k]];
        GROW(rev[t], nrev[t], crev[t]); rev[t][nrev[t]++] = i;
    }
    seenv = calloc((size_t)nq_ + 1, sizeof *seenv);
    Cp *cp = calloc((size_t)nq_ + 1, sizeof *cp);
    for (int i = 0; i < nq_; i++) { cp[i].x = i; reach(i, rev, nrev, &cp[i].files, &cp[i].lines); }
    qsort(cp, (size_t)nq_, sizeof *cp, cmpcp);
    fprintf(rm, "\n## The critical path: the thirty skeletons the most lines wait on, transitively\n\nOver the skeleton-to-skeleton imports of all crates (this tool's resolver, type imports count). The file's own lines are not in its sum. Files of one import circle carry nearly the same sum.\n\n| # | file | crate | own lines | circle | files waiting | lines waiting | READY |\n|---|---|---|---|---|---|---|---|\n");
    for (int i = 0; i < 30 && i < nq_; i++) {
        R *q = &Q[cp[i].x];
        char c[24] = "-";
        if (q->sccn > 1) snprintf(c, sizeof c, "scc %d", q->scc);
        fprintf(rm, "| %d | %s | %s | %d | %s | %d | %ld | %s |\n", i + 1, files[q->f].path, q->crate, q->lines, c, cp[i].files, cp[i].lines, q->wall ? "WALL" : q->ready ? "yes" : "no");
    }

    /* self-check: small Rust files that are no ledger row */
    walk_rs("crates");
    if (nsmall) qsort(small, (size_t)nsmall, sizeof *small, cmpstr);
    int nmod = 0, nforgot = 0, inrow = 0;
    fprintf(rm, "\n## Self-check: Rust files under crates/ of at most one line that are no ledger row\n\nRule: the one line is the stub form (starts `//! Port of`, ends `Not yet ported.`) = FORGOTTEN SKELETON; anything else (module declarations, an empty file) = MODULE FILE.\n\n| file | the line | which |\n|---|---|---|\n");
    for (int k = 0; k < nsmall; k++) {
        int r;
        for (r = 0; r < nrows; r++) if (!strcmp(rows[r].f[12], small[k])) break;
        if (r < nrows) { inrow++; continue; }
        char full[PATHN];
        static char l[4096];
        snprintf(full, sizeof full, "%s/%s", port_root, small[k]);
        FILE *f = fopen(full, "r");
        l[0] = 0;
        if (f) { if (!fgets(l, sizeof l, f)) l[0] = 0; fclose(f); }
        l[strcspn(l, "\r\n")] = 0;
        int stub = starts(l, "//! Port of") && ends(l, "Not yet ported.");
        if (stub) nforgot++; else nmod++;
        fprintf(rm, "| %s | `%.100s` | %s |\n", small[k], *l ? l : "(empty)", stub ? "FORGOTTEN SKELETON" : "module file");
    }
    fprintf(rm, "\nSmall Rust files: %d; ledger rows among them: %d; no ledger row: %d (module files %d, forgotten skeletons %d).\n", nsmall, inrow, nsmall - inrow, nmod, nforgot);
    fclose(rm);
    write_sheets(out, ix, n, ntests, tests, tdeps, tcases);
    fclose(unres);
    printf("commit %s; rows with rust file %d; skeletons %d (%ld lines, col5 %ld); services %d; rest %d (%ld lines, col5 %ld); ready %d (%ld); wall %d (%ld); not judged modules %d; tests %d, rows with cases %d; waits %d, without line %d; circles %d (ready %d); small rs %d (no row %d)\n",
           commit, nwith, nskel, lskel, lskel_ledger, nskel_svc, n, ltot, lrest_ledger, nready, lready, nwall, lwall, njm.n, ntests, ncasef, nwaits_all, nnoline, circ.n, circ_ready, nsmall, nsmall - inrow);
    return 0;
}
