/*
 * ledger.c: port ledger and lane generator for the ZCodium Rust port.
 *
 * Purpose   Turns the measured TypeScript import graph (reach.c output) into
 *             1. the port ledger: one row per in-scope TS file with its crate, Rust path, class,
 *                import-cycle size and dependency layer;
 *             2. lane maps: for a chosen scope, the smallest "hub" set to port first and the
 *                independent components that remain, packed into parallel lanes.
 * Usage     ledger build <pkgmap.tsv> <ts-root> <files.tsv> <edges.tsv> <outdir>
 *               pkgmap.tsv  "package<TAB>absolute dir" (reach.c input)
 *               files.tsv   reach.c "<prefix>.files.tsv" (rows of mode A are used)
 *               edges.tsv   reach.c "<prefix>.edges.tsv" (kind R|T, importer, imported)
 *               writes <outdir>/port.tsv, edges.tsv (ids), cycles.tsv, crates.tsv
 *           ledger lanes <outdir> <lanes> <max-lines-per-component> <scope-prefix>... [-- <done-prefix>...]
 *               scope/done prefixes match the ts_path column; rows with status "done" are done too.
 *               prints the hub set, the components and a lane packing; writes nothing.
 * Contract  Rust paths are unique (the program aborts on a collision). Control sums are printed:
 *           rows == mode-A files, line sum == reach.c total, edges == resolved edges inside the set.
 * Build     tcc -Wall -Werror -o ledger ledger.c
 */
#define _GNU_SOURCE
#include <ctype.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAXF 8192
#define MAXE 65536
#define MAXP 128

typedef struct {
    char *ts;    /* path relative to the TS root */
    char *pkg;   /* TS package name */
    char *crate; /* Rust crate */
    char *rs;    /* Rust path relative to the repo root, "" when the file gets no Rust file */
    char cls[8]; /* PORT | JS */
    char flags[32];
    long lines;
    int scc, scc_size, layer, done, in_scope, removed, comp;
} File;

static File f[MAXF];
static int nf;
static int ef[MAXE], et[MAXE];
static char ek[MAXE];
static int ne;

static struct {
    char name[128], dir[PATH_MAX];
} pk[MAXP];
static int npk;

static void die(const char *msg, const char *arg)
{
    fprintf(stderr, "ledger: %s%s%s\n", msg, arg ? ": " : "", arg ? arg : "");
    exit(1);
}

static char *xstrdup(const char *s)
{
    char *r = strdup(s);
    if (!r)
        die("out of memory", NULL);
    return r;
}

/* ---- naming ---- */

static const char *crate_of(const char *pkg)
{
    static const char *const map[][2] = {
        {"@zcode/shared", "zc-shared"},
        {"@zcode/contracts", "zc-contracts"},
        {"@zcode/model-option-map", "zc-option-map"},
        {"@zcode/provider", "zc-provider"},
        {"@zcode/provider-node", "zc-provider-node"},
        {"@zcode/core", "zc-core"},
        {"@zcode/adapters", "zc-adapters"},
        {"@zcode/bootstrap", "zc-bootstrap"},
        {"@zcode/cli", "zc-cli"},
        {"@zcode/tui", "zc-tui"},
        {"@zcode/i18n", "zc-i18n"},
        {"@zcode/shared-types", "zc-shared-types"},
        {"@zcode/zcode-cua", "zc-cua"},
        {"@zcode/dynamic-workflow", "zc-dwf"},
        {"@zcode/dynamic-workflow-runtime", "zc-dwf"},
        {"@zcode/services", "zc-services"},
        {"(none)", "zc-services"},
    };
    for (size_t i = 0; i < sizeof map / sizeof map[0]; i++)
        if (!strcmp(pkg, map[i][0]))
            return map[i][1];
    return NULL;
}

static int is_keyword(const char *s)
{
    static const char *const kw[] = {
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
        "mut", "pub", "ref", "return", "self", "static", "struct", "super", "trait", "true", "type",
        "unsafe", "use", "where", "while", "abstract", "become", "box", "do", "final", "macro",
        "override", "priv", "try", "typeof", "unsized", "virtual", "yield", "gen", "main", "lib",
        "mod_", NULL,
    };
    for (int i = 0; kw[i]; i++)
        if (!strcmp(s, kw[i]))
            return 1;
    return 0;
}

/* TS path segment -> Rust module name: camelCase and kebab-case to snake_case, keywords suffixed. */
static void snake(const char *in, char *out, size_t cap)
{
    size_t o = 0;
    for (size_t i = 0; in[i] && o + 3 < cap; i++) {
        unsigned char c = (unsigned char)in[i];
        if (isupper(c)) {
            int prev_lower = i > 0 && (islower((unsigned char)in[i - 1]) || isdigit((unsigned char)in[i - 1]));
            int next_lower = in[i + 1] && islower((unsigned char)in[i + 1]);
            int prev_upper = i > 0 && isupper((unsigned char)in[i - 1]);
            if (o > 0 && out[o - 1] != '_' && (prev_lower || (prev_upper && next_lower)))
                out[o++] = '_';
            out[o++] = (char)tolower(c);
        } else if (isalnum(c)) {
            out[o++] = (char)c;
        } else if (o > 0 && out[o - 1] != '_') {
            out[o++] = '_';
        }
    }
    while (o > 0 && out[o - 1] == '_')
        o--;
    out[o] = 0;
    if (!o || isdigit((unsigned char)out[0])) {
        memmove(out + 1, out, o + 1);
        out[0] = 'n';
        o++;
    }
    if (is_keyword(out) && o + 2 < cap) {
        out[o++] = '_';
        out[o] = 0;
    }
}

static int pkg_index(const char *name)
{
    for (int i = 0; i < npk; i++)
        if (!strcmp(pk[i].name, name))
            return i;
    return -1;
}

/* Package directory that owns an absolute path (longest match), or -1. */
static int owner(const char *abs)
{
    int best = -1;
    size_t bl = 0;
    for (int i = 0; i < npk; i++) {
        size_t l = strlen(pk[i].dir);
        if (!strncmp(abs, pk[i].dir, l) && abs[l] == '/' && l > bl) {
            bl = l;
            best = i;
        }
    }
    return best;
}

static int is_dir_sibling(const char *abs_no_ext)
{
    char cmd[PATH_MAX + 16];
    snprintf(cmd, sizeof cmd, "%s", abs_no_ext);
    FILE *d = fopen(cmd, "r"); /* opening a directory for reading succeeds on Linux; fread fails */
    if (!d)
        return 0;
    char probe;
    size_t got = fread(&probe, 1, 1, d);
    int isdir = got == 0 && ferror(d);
    fclose(d);
    return isdir;
}

/* Builds the Rust path of file i from its TS location. */
static void rust_path(int i, const char *abs)
{
    static const char *const exts[] = {".d.ts", ".tsx", ".ts", ".mts", ".cts", ".mjs", ".cjs", ".jsx", ".js", NULL};
    int p = owner(abs);
    const char *rel = p >= 0 ? abs + strlen(pk[p].dir) + 1 : strrchr(abs, '/') + 1;
    char sub[64] = "";
    if (p < 0 || !strcmp(f[i].pkg, "(none)")) {
        /* services files: keep their path under packages/services/src */
        const char *s = strstr(abs, "/packages/services/src/");
        rel = s ? s + strlen("/packages/services/src/") : rel;
    } else if (!strcmp(f[i].pkg, "@zcode/dynamic-workflow-runtime")) {
        strcpy(sub, "runtime/");
    }
    if (!strncmp(rel, "src/", 4))
        rel += 4;

    char stemmed[PATH_MAX];
    snprintf(stemmed, sizeof stemmed, "%s", rel);
    size_t L = strlen(stemmed);
    for (int e = 0; exts[e]; e++) {
        size_t l = strlen(exts[e]);
        if (L > l && !strcmp(stemmed + L - l, exts[e])) {
            stemmed[L - l] = 0;
            break;
        }
    }
    /* a file "foo.ts" beside a directory "foo/" becomes "foo/foo.rs" (module foo::foo) */
    char abs_stem[PATH_MAX];
    snprintf(abs_stem, sizeof abs_stem, "%.*s", (int)(strlen(abs) - (strlen(rel) - strlen(stemmed))), abs);
    int beside_dir = is_dir_sibling(abs_stem);

    char out[PATH_MAX];
    int o = snprintf(out, sizeof out, "crates/%s/src/%s", f[i].crate, sub);
    char seg[256], last[256] = "";
    const char *s = stemmed;
    while (*s) {
        const char *slash = strchr(s, '/');
        size_t len = slash ? (size_t)(slash - s) : strlen(s);
        char raw[256];
        snprintf(raw, sizeof raw, "%.*s", (int)len, s);
        snake(raw, seg, sizeof seg);
        if (!slash && !strcmp(sub, "") && !strchr(stemmed, '/') && (!strcmp(raw, "main") || !strcmp(raw, "lib")))
            snprintf(seg, sizeof seg, "%.200s_", raw);
        o += snprintf(out + o, sizeof out - (size_t)o, "%s%s", seg, slash ? "/" : "");
        snprintf(last, sizeof last, "%s", seg);
        s += len + (slash ? 1 : 0);
    }
    if (beside_dir)
        o += snprintf(out + o, sizeof out - (size_t)o, "/%s", last);
    snprintf(out + o, sizeof out - (size_t)o, ".rs");
    f[i].rs = xstrdup(out);
}

/* ---- graph ---- */

static int *adj_start, *adj;

static void build_adjacency(void)
{
    adj_start = calloc((size_t)nf + 2, sizeof *adj_start);
    adj = calloc((size_t)ne + 1, sizeof *adj);
    if (!adj_start || !adj)
        die("out of memory", NULL);
    for (int e = 0; e < ne; e++)
        adj_start[ef[e] + 2]++;
    for (int i = 0; i < nf; i++)
        adj_start[i + 2] += adj_start[i + 1];
    for (int e = 0; e < ne; e++)
        adj[adj_start[ef[e] + 1]++] = et[e];
}

/* Iterative Tarjan: fills scc, scc_size; SCC ids are in reverse topological order (0 = a sink). */
static int tarjan(void)
{
    int *index = malloc(sizeof(int) * (size_t)nf), *low = malloc(sizeof(int) * (size_t)nf);
    int *stack = malloc(sizeof(int) * (size_t)nf), *onstack = calloc((size_t)nf, sizeof(int));
    int *call = malloc(sizeof(int) * (size_t)nf), *iter = malloc(sizeof(int) * (size_t)nf);
    int counter = 0, sp = 0, nscc = 0;
    if (!index || !low || !stack || !onstack || !call || !iter)
        die("out of memory", NULL);
    for (int i = 0; i < nf; i++)
        index[i] = -1;
    for (int root = 0; root < nf; root++) {
        if (index[root] >= 0)
            continue;
        int cp = 0;
        call[cp] = root;
        iter[cp] = adj_start[root];
        index[root] = low[root] = counter++;
        stack[sp++] = root;
        onstack[root] = 1;
        while (cp >= 0) {
            int v = call[cp];
            if (iter[cp] < adj_start[v + 1]) {
                int w = adj[iter[cp]++];
                if (index[w] < 0) {
                    index[w] = low[w] = counter++;
                    stack[sp++] = w;
                    onstack[w] = 1;
                    call[++cp] = w;
                    iter[cp] = adj_start[w];
                } else if (onstack[w] && index[w] < low[v]) {
                    low[v] = index[w];
                }
            } else {
                if (low[v] == index[v]) {
                    int size = 0, w, first = sp;
                    do {
                        w = stack[--sp];
                        onstack[w] = 0;
                        f[w].scc = nscc;
                        size++;
                    } while (w != v);
                    for (int k = sp; k < first; k++)
                        f[stack[k]].scc_size = size;
                    nscc++;
                }
                cp--;
                if (cp >= 0 && low[v] < low[call[cp]])
                    low[call[cp]] = low[v];
            }
        }
    }
    free(index);
    free(low);
    free(stack);
    free(onstack);
    free(call);
    free(iter);
    return nscc;
}

/* layer = longest dependency chain below a file, counted in SCCs (0 = depends on nothing). */
static void layers(int nscc)
{
    int *sl = calloc((size_t)nscc, sizeof(int));
    if (!sl)
        die("out of memory", NULL);
    /* SCC ids are reverse topological: every edge goes from a higher-or-equal id to a lower one */
    for (int s = 0; s < nscc; s++)
        for (int i = 0; i < nf; i++)
            if (f[i].scc == s)
                for (int a = adj_start[i]; a < adj_start[i + 1]; a++)
                    if (f[adj[a]].scc != s && sl[f[adj[a]].scc] + 1 > sl[s])
                        sl[s] = sl[f[adj[a]].scc] + 1;
    for (int i = 0; i < nf; i++)
        f[i].layer = sl[f[i].scc];
    free(sl);
}

/* ---- build ---- */

static int find_ts_abs(char **abs, const char *path)
{
    for (int i = 0; i < nf; i++)
        if (!strcmp(abs[i], path))
            return i;
    return -1;
}

static int cmp_str(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }

static int cmd_build(char **argv)
{
    const char *pkgmap = argv[2], *root = argv[3], *files = argv[4], *edges = argv[5], *outdir = argv[6];
    char line[PATH_MAX * 2 + 64], path[PATH_MAX];
    static char *abs[MAXF];

    FILE *m = fopen(pkgmap, "r");
    if (!m)
        die("cannot open", pkgmap);
    while (fgets(line, sizeof line, m) && npk < MAXP) {
        char *t = strchr(line, '\t');
        if (!t)
            continue;
        *t = 0;
        t[1 + strcspn(t + 1, "\r\n")] = 0;
        snprintf(pk[npk].name, sizeof pk[npk].name, "%.127s", line);
        snprintf(pk[npk].dir, sizeof pk[npk].dir, "%s", t + 1);
        npk++;
    }
    fclose(m);

    FILE *ff = fopen(files, "r");
    if (!ff)
        die("cannot open", files);
    long total = 0;
    size_t rl = strlen(root);
    while (fgets(line, sizeof line, ff)) {
        char mode, pkg[128];
        long lines, nb;
        if (sscanf(line, "%c\t%127[^\t]\t%ld\t%ld\t%4095[^\n]", &mode, pkg, &lines, &nb, path) != 5 || mode != 'A')
            continue;
        if (nf == MAXF)
            die("too many files", NULL);
        if (strncmp(path, root, rl) || path[rl] != '/')
            die("file outside the TS root", path);
        const char *crate = crate_of(pkg);
        if (!crate)
            die("no crate mapping for package", pkg);
        abs[nf] = xstrdup(path);
        f[nf].ts = xstrdup(path + rl + 1);
        f[nf].pkg = xstrdup(pkg);
        f[nf].crate = xstrdup(crate);
        f[nf].lines = lines;
        strcpy(f[nf].cls, !strcmp(crate, "zc-dwf") ? "JS" : "PORT");
        total += lines;
        nf++;
    }
    fclose(ff);
    (void)pkg_index;

    FILE *fe = fopen(edges, "r");
    if (!fe)
        die("cannot open", edges);
    long raw_edges = 0, dup = 0;
    static char *seen[MAXE];
    int nseen = 0;
    while (fgets(line, sizeof line, fe)) {
        char kind, from[PATH_MAX], to[PATH_MAX];
        if (sscanf(line, "%c\t%4095[^\t]\t%4095[^\n]", &kind, from, to) != 3)
            continue;
        raw_edges++;
        int a = find_ts_abs(abs, from), b = find_ts_abs(abs, to);
        if (a < 0 || b < 0)
            die("edge endpoint missing from the file list", a < 0 ? from : to);
        if (a == b)
            continue;
        /* one edge per ordered pair; a runtime edge wins over a type-only edge */
        int found = -1;
        for (int e = adj_start ? 0 : 0; e < ne; e++)
            if (ef[e] == a && et[e] == b) {
                found = e;
                break;
            }
        if (found >= 0) {
            dup++;
            if (kind == 'R')
                ek[found] = 'R';
            continue;
        }
        if (ne == MAXE)
            die("too many edges", NULL);
        ef[ne] = a;
        et[ne] = b;
        ek[ne] = kind;
        ne++;
    }
    fclose(fe);
    (void)seen;
    (void)nseen;

    for (int i = 0; i < nf; i++)
        rust_path(i, abs[i]);

    /* JS-class files keep a Rust file only when ported code imports them (their types are needed) */
    for (int e = 0; e < ne; e++)
        if (!strcmp(f[et[e]].cls, "JS") && strcmp(f[ef[e]].cls, "JS"))
            strcpy(f[et[e]].flags, "types");
    for (int i = 0; i < nf; i++) {
        static const char *const zai[] = {"off-peak", "offpeak", "off_peak", "highspeed", "bigmodel", "zhipu",
                                          "coding-plan", "codingplan", "start-plan", "startplan", "zai", NULL};
        char low[PATH_MAX];
        size_t k = 0;
        for (; f[i].ts[k] && k + 1 < sizeof low; k++)
            low[k] = (char)tolower((unsigned char)f[i].ts[k]);
        low[k] = 0;
        for (int z = 0; zai[z]; z++)
            if (strstr(low, zai[z])) {
                strcat(f[i].flags, f[i].flags[0] ? ",zai?" : "zai?");
                break;
            }
        if (!strcmp(f[i].cls, "JS") && !strstr(f[i].flags, "types"))
            f[i].rs = xstrdup("");
    }

    /* Rust path uniqueness */
    static char *paths[MAXF];
    int np = 0;
    for (int i = 0; i < nf; i++)
        if (f[i].rs[0])
            paths[np++] = f[i].rs;
    qsort(paths, (size_t)np, sizeof *paths, cmp_str);
    int collisions = 0;
    for (int i = 1; i < np; i++)
        if (!strcmp(paths[i], paths[i - 1])) {
            fprintf(stderr, "COLLISION: %s\n", paths[i]);
            collisions++;
        }
    if (collisions)
        die("Rust path collisions; fix the naming rules", NULL);

    build_adjacency();
    int nscc = tarjan();
    layers(nscc);

    char fn[PATH_MAX];
    snprintf(fn, sizeof fn, "%s/port.tsv", outdir);
    FILE *o = fopen(fn, "w");
    if (!o)
        die("cannot write", fn);
    fprintf(o, "id\tclass\tflags\tcrate\tlines\tscc\tscc_size\tlayer\twave\tlane\tstatus\tts_path\trust_path\n");
    for (int i = 0; i < nf; i++)
        fprintf(o, "%d\t%s\t%s\t%s\t%ld\t%d\t%d\t%d\t\t\ttodo\t%s\t%s\n", i, f[i].cls, f[i].flags, f[i].crate,
                f[i].lines, f[i].scc, f[i].scc_size, f[i].layer, f[i].ts, f[i].rs);
    fclose(o);

    snprintf(fn, sizeof fn, "%s/edges.tsv", outdir);
    o = fopen(fn, "w");
    if (!o)
        die("cannot write", fn);
    for (int e = 0; e < ne; e++)
        fprintf(o, "%d\t%d\t%c\n", ef[e], et[e], ek[e]);
    fclose(o);

    snprintf(fn, sizeof fn, "%s/cycles.tsv", outdir);
    o = fopen(fn, "w");
    if (!o)
        die("cannot write", fn);
    int ncyc = 0, maxcyc = 0;
    long cyc_lines = 0;
    for (int s = 0; s < nscc; s++) {
        int size = 0;
        long lines = 0;
        for (int i = 0; i < nf; i++)
            if (f[i].scc == s) {
                size++;
                lines += f[i].lines;
            }
        if (size < 2)
            continue;
        ncyc++;
        cyc_lines += lines;
        if (size > maxcyc)
            maxcyc = size;
        fprintf(o, "scc %d\t%d files\t%ld lines\n", s, size, lines);
        for (int i = 0; i < nf; i++)
            if (f[i].scc == s)
                fprintf(o, "\t%ld\t%s\n", f[i].lines, f[i].ts);
    }
    fclose(o);

    /* crate level: sizes, dependency edges, cycle check */
    static const char *crates[64];
    int nc = 0;
    for (int i = 0; i < nf; i++) {
        int k = 0;
        for (; k < nc; k++)
            if (!strcmp(crates[k], f[i].crate))
                break;
        if (k == nc)
            crates[nc++] = f[i].crate;
    }
    static int cdep[64][64];
    for (int e = 0; e < ne; e++) {
        int a = 0, b = 0;
        while (strcmp(crates[a], f[ef[e]].crate))
            a++;
        while (strcmp(crates[b], f[et[e]].crate))
            b++;
        if (a != b)
            cdep[a][b]++;
    }
    snprintf(fn, sizeof fn, "%s/crates.tsv", outdir);
    o = fopen(fn, "w");
    if (!o)
        die("cannot write", fn);
    int crate_cycles = 0;
    for (int a = 0; a < nc; a++) {
        int files_n = 0, rs_n = 0;
        long lines = 0;
        for (int i = 0; i < nf; i++)
            if (!strcmp(f[i].crate, crates[a])) {
                files_n++;
                lines += f[i].lines;
                rs_n += f[i].rs[0] != 0;
            }
        fprintf(o, "%s\t%d\t%d\t%ld\t", crates[a], files_n, rs_n, lines);
        for (int b = 0; b < nc; b++)
            if (cdep[a][b]) {
                fprintf(o, "%s(%d) ", crates[b], cdep[a][b]);
                if (cdep[b][a]) {
                    crate_cycles++;
                    fprintf(stderr, "CRATE CYCLE: %s <-> %s (%d / %d edges)\n", crates[a], crates[b], cdep[a][b], cdep[b][a]);
                }
            }
        fprintf(o, "\n");
    }
    fclose(o);

    int rs_files = 0, js_files = 0, zai = 0;
    long js_lines = 0;
    for (int i = 0; i < nf; i++) {
        rs_files += f[i].rs[0] != 0;
        if (!strcmp(f[i].cls, "JS")) {
            js_files++;
            js_lines += f[i].lines;
        }
        zai += strstr(f[i].flags, "zai?") != NULL;
    }
    printf("ledger build: %d files, %ld lines, %d unique edges (%ld raw, %ld merged duplicates)\n", nf, total, ne,
           raw_edges, dup);
    printf("  Rust files planned: %d; JS-class files: %d (%ld lines); flagged zai?: %d\n", rs_files, js_files, js_lines, zai);
    printf("  import cycles: %d (largest %d files, %ld lines in cycles); SCCs %d; crates %d; crate-level 2-cycles %d\n",
           ncyc, maxcyc, cyc_lines, nscc, nc, crate_cycles / 2);
    int maxlayer = 0;
    for (int i = 0; i < nf; i++)
        if (f[i].layer > maxlayer)
            maxlayer = f[i].layer;
    printf("  deepest dependency layer: %d\n", maxlayer);
    return crate_cycles ? 1 : 0;
}

/* ---- lanes ---- */

static int has_prefix_any(const char *s, char **list, int n)
{
    for (int i = 0; i < n; i++)
        if (!strncmp(s, list[i], strlen(list[i])))
            return 1;
    return 0;
}

static int parent[MAXF];
static int find_root(int x)
{
    while (parent[x] != x) {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    return x;
}

/* Components of the scope files that are not removed; returns the largest component's lines. */
static long components(long *comp_lines, int *ncomp_out)
{
    for (int i = 0; i < nf; i++)
        parent[i] = i;
    for (int e = 0; e < ne; e++) {
        int a = ef[e], b = et[e];
        if (f[a].in_scope && f[b].in_scope && !f[a].removed && !f[b].removed)
            parent[find_root(a)] = find_root(b);
    }
    long best = 0;
    int nc = 0;
    for (int i = 0; i < nf; i++)
        comp_lines[i] = 0;
    for (int i = 0; i < nf; i++)
        if (f[i].in_scope && !f[i].removed)
            comp_lines[find_root(i)] += f[i].lines;
    for (int i = 0; i < nf; i++)
        if (comp_lines[i] > 0) {
            nc++;
            if (comp_lines[i] > best)
                best = comp_lines[i];
        }
    *ncomp_out = nc;
    return best;
}

static long *sort_key;
static int cmp_desc(const void *a, const void *b)
{
    long x = sort_key[*(const int *)a], y = sort_key[*(const int *)b];
    return x < y ? 1 : x > y ? -1 : 0;
}

static int cmd_lanes(int argc, char **argv)
{
    const char *outdir = argv[2];
    int lanes = atoi(argv[3]);
    long maxcomp = atol(argv[4]);
    char fn[PATH_MAX], line[PATH_MAX * 2 + 256];
    char *scope[64], *donep[64];
    int ns = 0, nd = 0, after = 0;
    for (int i = 5; i < argc; i++) {
        if (!strcmp(argv[i], "--")) {
            after = 1;
            continue;
        }
        if (after)
            donep[nd++] = argv[i];
        else
            scope[ns++] = argv[i];
    }
    if (lanes < 1 || lanes > 64 || ns < 1)
        die("usage: ledger lanes <outdir> <lanes> <max-lines> <scope-prefix>... [-- <done-prefix>...]", NULL);

    snprintf(fn, sizeof fn, "%s/port.tsv", outdir);
    FILE *p = fopen(fn, "r");
    if (!p)
        die("cannot open", fn);
    if (!fgets(line, sizeof line, p))
        die("empty ledger", fn);
    while (fgets(line, sizeof line, p)) {
        char *col[13];
        int c = 0;
        char *s = line;
        s[strcspn(s, "\n")] = 0;
        while (c < 13) {
            col[c++] = s;
            char *t = strchr(s, '\t');
            if (!t)
                break;
            *t = 0;
            s = t + 1;
        }
        if (c < 13)
            continue;
        int i = atoi(col[0]);
        if (i != nf || nf == MAXF)
            die("ledger ids are not dense", col[0]);
        snprintf(f[i].cls, sizeof f[i].cls, "%s", col[1]);
        f[i].lines = atol(col[4]);
        f[i].scc = atoi(col[5]);
        f[i].scc_size = atoi(col[6]);
        f[i].layer = atoi(col[7]);
        f[i].ts = xstrdup(col[11]);
        f[i].rs = xstrdup(col[12]);
        f[i].done = !strcmp(col[10], "done") || has_prefix_any(f[i].ts, donep, nd);
        f[i].in_scope = !f[i].done && f[i].rs[0] && has_prefix_any(f[i].ts, scope, ns);
        nf++;
    }
    fclose(p);
    snprintf(fn, sizeof fn, "%s/edges.tsv", outdir);
    FILE *e = fopen(fn, "r");
    if (!e)
        die("cannot open", fn);
    while (ne < MAXE && fscanf(e, "%d\t%d\t%c\n", &ef[ne], &et[ne], &ek[ne]) == 3)
        ne++;
    fclose(e);

    int scope_files = 0;
    long scope_lines = 0;
    for (int i = 0; i < nf; i++)
        if (f[i].in_scope) {
            scope_files++;
            scope_lines += f[i].lines;
        }
    /* dependencies that are neither done nor in scope: the scope cannot compile without them */
    int outside = 0;
    for (int k = 0; k < ne; k++)
        if (f[ef[k]].in_scope && !f[et[k]].in_scope && !f[et[k]].done && f[et[k]].rs[0]) {
            if (outside < 12)
                printf("OUTSIDE DEPENDENCY: %s -> %s\n", f[ef[k]].ts, f[et[k]].ts);
            outside++;
        }
    printf("scope: %d files, %ld lines; dependencies outside scope and not done: %d\n", scope_files, scope_lines, outside);

    /* hub removal: take the file with the most scope-internal importers until components are small */
    static long comp_lines[MAXF];
    static int indeg[MAXF];
    int ncomp, hubs = 0;
    long hub_lines = 0;
    long largest = components(comp_lines, &ncomp);
    while (largest > maxcomp) {
        int root = -1;
        for (int i = 0; i < nf; i++)
            if (comp_lines[i] == largest) {
                root = i;
                break;
            }
        for (int i = 0; i < nf; i++)
            indeg[i] = 0;
        for (int k = 0; k < ne; k++)
            if (f[ef[k]].in_scope && f[et[k]].in_scope && !f[ef[k]].removed && !f[et[k]].removed &&
                find_root(et[k]) == root)
                indeg[et[k]]++;
        int best = -1;
        for (int i = 0; i < nf; i++)
            if (f[i].in_scope && !f[i].removed && find_root(i) == root && (best < 0 || indeg[i] > indeg[best]))
                best = i;
        if (best < 0 || indeg[best] == 0)
            break;
        /* a hub takes its whole import cycle with it */
        for (int i = 0; i < nf; i++)
            if (f[i].in_scope && !f[i].removed && f[i].scc == f[best].scc) {
                f[i].removed = 1;
                hubs++;
                hub_lines += f[i].lines;
            }
        largest = components(comp_lines, &ncomp);
    }
    printf("hub set (port first, in layer order): %d files, %ld lines; remaining: %d components, largest %ld lines\n",
           hubs, hub_lines, ncomp, largest);
    for (int layer = 0; layer < 4096; layer++)
        for (int i = 0; i < nf; i++)
            if (f[i].removed && f[i].layer == layer)
                printf("HUB\t%d\t%ld\t%s\n", f[i].layer, f[i].lines, f[i].ts);

    /* pack components into lanes, largest first, always into the lightest lane */
    static int order[MAXF];
    static long lane_lines[64];
    static int lane_of[MAXF];
    int no = 0;
    for (int i = 0; i < nf; i++)
        if (comp_lines[i] > 0)
            order[no++] = i;
    sort_key = comp_lines;
    qsort(order, (size_t)no, sizeof *order, cmp_desc);
    for (int k = 0; k < no; k++) {
        int best = 0;
        for (int l = 1; l < lanes; l++)
            if (lane_lines[l] < lane_lines[best])
                best = l;
        lane_lines[best] += comp_lines[order[k]];
        lane_of[order[k]] = best + 1;
    }
    for (int l = 0; l < lanes; l++)
        printf("LANE %d: %ld lines\n", l + 1, lane_lines[l]);
    for (int i = 0; i < nf; i++)
        if (f[i].in_scope && !f[i].removed)
            printf("FILE\t%d\t%d\t%ld\t%s\n", lane_of[find_root(i)], f[i].layer, f[i].lines, f[i].ts);
    return 0;
}

int main(int argc, char **argv)
{
    if (argc == 7 && !strcmp(argv[1], "build"))
        return cmd_build(argv);
    if (argc >= 6 && !strcmp(argv[1], "lanes"))
        return cmd_lanes(argc, argv);
    fprintf(stderr, "usage: ledger build <pkgmap.tsv> <ts-root> <files.tsv> <edges.tsv> <outdir>\n"
                    "       ledger lanes <outdir> <lanes> <max-lines-per-component> <scope-prefix>... [-- <done-prefix>...]\n");
    return 2;
}
