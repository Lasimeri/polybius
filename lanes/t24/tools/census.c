/* Census of the original's source files against the port ledger.
 * Run from anywhere:
 *   tcc -Wall -Werror -run census.c ORIGINAL_ROOT LEDGER_TSV JQ_PROGRAM OUT_DIR [SCOPE_PREFIX]
 * Writes into OUT_DIR: census.tsv edges.tsv unresolved.tsv gaps.tsv banned.tsv
 * proposed-rows.tsv summary.tsv check.txt
 * With SCOPE_PREFIX only census rows under that prefix are written. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include <dirent.h>
#include <sys/stat.h>
#include <regex.h>

#define PATHN 1024

typedef struct {
    char *path;            /* relative to the original's root */
    long lines;
    int ledger;            /* index into rows, or -1 */
    int imported_by;       /* distinct ledger files */
    int imported_by_stmt;  /* distinct ledger files, static statements only */
    int url_by;
    int *out;              /* edge indexes */
    int nout, cout;
} File;

typedef struct { int from, to; char kind; char *spec; } Edge;
typedef struct { char *f[13]; int file; } Row;
typedef struct { char *key, *cond, *target; } Exp;
typedef struct { char *dir, *name; Exp *e; int ne, ce; char *main_, *module_, *types_, *source_; } Pkg;

static File *files; static int nfiles, cfiles;
static Edge *edges; static int nedges, cedges;
static Row *rows; static int nrows, crows;
static Pkg *pkgs; static int npkgs, cpkgs;
static char **pjson; static int npjson, cpjson;
static const char *root;
static long skipped_dirs_files[5];
static FILE *unres;
static long n_unres_rel, n_unres_ws, n_external;
static FILE *excluded_f;
static FILE *strf;               /* program-like strings of ledger files */

#define GROW(a, n, c) do { if ((n) == (c)) { (c) = (c) ? (c) * 2 : 64; (a) = realloc((a), (size_t)(c) * sizeof *(a)); if (!(a)) { perror("realloc"); exit(2); } } } while (0)

static int ends(const char *s, const char *e) {
    size_t a = strlen(s), b = strlen(e);
    return a >= b && !strcmp(s + a - b, e);
}
static int starts(const char *s, const char *p) { return !strncmp(s, p, strlen(p)); }

static int is_source_name(const char *n) {
    if (ends(n, ".d.ts")) return 0;
    return ends(n, ".ts") || ends(n, ".tsx") || ends(n, ".js") || ends(n, ".mjs") || ends(n, ".cjs");
}

static const char *SKIP[5] = { "node_modules", "dist", "dist-types", "build", "coverage" };

static void walk(const char *rel, int skipped) {
    char full[PATHN];
    snprintf(full, sizeof full, "%s%s%s", root, *rel ? "/" : "", rel);
    DIR *d = opendir(full);
    if (!d) { fprintf(stderr, "cannot open %s\n", full); exit(2); }
    struct dirent *de;
    while ((de = readdir(d))) {
        const char *n = de->d_name;
        if (!strcmp(n, ".") || !strcmp(n, "..") || !strcmp(n, ".git")) continue;
        char sub[PATHN], subf[PATHN];
        snprintf(sub, sizeof sub, "%s%s%s", rel, *rel ? "/" : "", n);
        snprintf(subf, sizeof subf, "%s/%s", root, sub);
        struct stat st;
        if (lstat(subf, &st)) continue;
        if (S_ISDIR(st.st_mode)) {
            int sk = skipped;
            if (!strcmp(n, "node_modules")) continue;
            if (!strcmp(n, ".turbo")) continue;
            for (int i = 1; i < 5; i++) if (!strcmp(n, SKIP[i])) sk = i + 1;
            walk(sub, sk);
        } else if (S_ISREG(st.st_mode)) {
            if (skipped) {
                if (is_source_name(n)) { skipped_dirs_files[skipped - 1]++; fprintf(excluded_f, "%s\t%s\n", SKIP[skipped - 1], sub); }
                continue;
            }
            if (!strcmp(n, "package.json")) { GROW(pjson, npjson, cpjson); pjson[npjson++] = strdup(sub); }
            if (is_source_name(n)) {
                GROW(files, nfiles, cfiles);
                File *f = &files[nfiles++];
                memset(f, 0, sizeof *f);
                f->path = strdup(sub);
                f->ledger = -1;
            }
        }
    }
    closedir(d);
}

static int cmpfile(const void *a, const void *b) { return strcmp(((const File *)a)->path, ((const File *)b)->path); }
static int find_file(const char *p) {
    int lo = 0, hi = nfiles - 1;
    while (lo <= hi) {
        int m = (lo + hi) / 2, c = strcmp(p, files[m].path);
        if (!c) return m;
        if (c < 0) hi = m - 1; else lo = m + 1;
    }
    return -1;
}

static char *slurp(const char *rel, long *len) {
    char full[PATHN];
    snprintf(full, sizeof full, "%s/%s", root, rel);
    FILE *f = fopen(full, "rb");
    if (!f) { fprintf(stderr, "cannot read %s\n", full); exit(2); }
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    char *b = malloc((size_t)n + 1);
    if (!b || fread(b, 1, (size_t)n, f) != (size_t)n) { fprintf(stderr, "short read %s\n", full); exit(2); }
    b[n] = 0;
    fclose(f);
    if (len) *len = n;
    return b;
}

/* normalise a relative path with . and .. ; returns 0 if it leaves the root */
static int normalise(const char *in, char *out) {
    char tmp[PATHN];
    char *seg[128];
    int n = 0;
    snprintf(tmp, sizeof tmp, "%s", in);
    for (char *s = strtok(tmp, "/"); s; s = strtok(NULL, "/")) {
        if (!strcmp(s, ".")) continue;
        if (!strcmp(s, "..")) { if (!n) return 0; n--; continue; }
        if (n < 128) seg[n++] = s;
    }
    out[0] = 0;
    for (int i = 0; i < n; i++) {
        if (i) strcat(out, "/");
        strcat(out, seg[i]);
    }
    return 1;
}

/* resolve a path (no leading ./) to a source file */
static int resolve_path(const char *p) {
    static const char *END[] = { ".js", ".ts", ".tsx", ".mjs", ".cjs", "/index.js", "/index.ts", "/index.tsx", "/index.mjs" };
    int i = find_file(p);
    if (i >= 0) return i;
    char b[PATHN];
    /* an ESM specifier ./x.js names the source file x.ts or x.tsx */
    static const char *JSE[] = { ".js", ".jsx", ".mjs", ".cjs" };
    for (int k = 0; k < 4; k++) if (ends(p, JSE[k])) {
        int stem = (int)(strlen(p) - strlen(JSE[k]));
        snprintf(b, sizeof b, "%.*s.ts", stem, p);
        if ((i = find_file(b)) >= 0) return i;
        snprintf(b, sizeof b, "%.*s.tsx", stem, p);
        if ((i = find_file(b)) >= 0) return i;
    }
    for (int k = 0; k < 9; k++) {
        snprintf(b, sizeof b, "%s%s", p, END[k]);
        if ((i = find_file(b)) >= 0) return i;
    }
    return -1;
}

/* a package.json target such as ./dist/x.js or ./src/x.ts, relative to dir */
static int resolve_target(const char *dir, const char *t) {
    char j[PATHN], n[PATHN];
    snprintf(j, sizeof j, "%s/%s", dir, t);
    if (!normalise(j, n)) return -1;
    char *dist = strstr(n + strlen(dir), "/dist/");
    if (!dist) return resolve_path(n);
    char m[PATHN], stem[PATHN];
    snprintf(m, sizeof m, "%.*s/src/%s", (int)(dist - n), n, dist + 6);
    snprintf(stem, sizeof stem, "%s", m);
    if (ends(stem, ".d.ts")) stem[strlen(stem) - 5] = 0;
    else if (ends(stem, ".js")) stem[strlen(stem) - 3] = 0;
    int i = resolve_path(stem);
    if (i >= 0) return i;
    snprintf(m, sizeof m, "%.*s/%s", (int)(dist - n), n, dist + 6);
    return resolve_path(m);
}

static void load_packages(const char *jqprog) {
    for (int k = 0; k < npjson; k++) {
        char cmd[PATHN * 3];
        snprintf(cmd, sizeof cmd, "jq -r -f '%s' '%s/%s'", jqprog, root, pjson[k]);
        FILE *p = popen(cmd, "r");
        if (!p) { perror("jq"); exit(2); }
        GROW(pkgs, npkgs, cpkgs);
        Pkg *pk = &pkgs[npkgs++];
        memset(pk, 0, sizeof *pk);
        pk->dir = strdup(pjson[k]);
        char *sl = strrchr(pk->dir, '/');
        if (sl) *sl = 0; else pk->dir[0] = 0;
        char line[PATHN * 2];
        while (fgets(line, sizeof line, p)) {
            line[strcspn(line, "\n")] = 0;
            char *c[4] = { 0 };
            int n = 0;
            for (char *s = line; n < 4; n++) {
                c[n] = s;
                char *t = strchr(s, '\t');
                if (!t) { n++; break; }
                *t = 0;
                s = t + 1;
            }
            if (!strcmp(c[0], "N")) pk->name = strdup(c[1] ? c[1] : "");
            else if (!strcmp(c[0], "E") && n == 4) {
                GROW(pk->e, pk->ne, pk->ce);
                Exp *e = &pk->e[pk->ne++];
                e->key = strdup(c[1]);
                e->cond = strdup(c[2]);
                e->target = strdup(c[3]);
            } else if (!strcmp(c[0], "M") && n >= 3) {
                char *v = strdup(c[2]);
                if (!strcmp(c[1], "main")) pk->main_ = v;
                else if (!strcmp(c[1], "module")) pk->module_ = v;
                else if (!strcmp(c[1], "types")) pk->types_ = v;
                else pk->source_ = v;
            }
        }
        if (pclose(p)) { fprintf(stderr, "jq failed on %s\n", pjson[k]); exit(2); }
    }
}

static int cond_rank(const char *c) {
    if (strstr(c, "source")) return 0;
    if (strstr(c, "development")) return 1;
    if (strstr(c, "import")) return 2;
    if (strstr(c, "default")) return 3;
    if (strstr(c, "require")) return 4;
    return 5;
}

/* match key (maybe with one *) in pk's map; returns file index or -1; *hit set when the key matched */
static int resolve_key(const Pkg *pk, const char *key, int *hit) {
    char star[PATHN] = "";
    const char *best = NULL;
    *hit = 0;
    for (int i = 0; i < pk->ne; i++) if (!strcmp(pk->e[i].key, key)) { best = pk->e[i].key; break; }
    if (!best) for (int i = 0; i < pk->ne; i++) {
        const char *k = pk->e[i].key, *s = strchr(k, '*');
        if (!s) continue;
        size_t a = (size_t)(s - k), b = strlen(s + 1), n = strlen(key);
        if (n >= a + b && !strncmp(k, key, a) && !strcmp(key + n - b, s + 1)) {
            snprintf(star, sizeof star, "%.*s", (int)(n - a - b), key + a);
            best = k;
            break;
        }
    }
    if (!best) return -1;
    *hit = 1;
    for (int r = 0; r <= 5; r++) for (int i = 0; i < pk->ne; i++) {
        if (strcmp(pk->e[i].key, best) || cond_rank(pk->e[i].cond) != r) continue;
        char t[PATHN];
        const char *tg = pk->e[i].target, *s = strchr(tg, '*');
        if (s) snprintf(t, sizeof t, "%.*s%s%s", (int)(s - tg), tg, star, s + 1);
        else snprintf(t, sizeof t, "%s", tg);
        int f = resolve_target(pk->dir, t);
        if (f >= 0) return f;
    }
    return -1;
}

static void add_edge(int from, int to, char kind, const char *spec) {
    GROW(edges, nedges, cedges);
    Edge *e = &edges[nedges];
    e->from = from; e->to = to; e->kind = kind; e->spec = strdup(spec);
    File *f = &files[from];
    GROW(f->out, f->nout, f->cout);
    f->out[f->nout++] = nedges++;
}

static int resolve_spec(int from, const char *spec0, char kind) {
    char spec[PATHN];
    snprintf(spec, sizeof spec, "%s", spec0);
    char *q = strchr(spec, '?');
    if (q) *q = 0;
    const char *imp = files[from].path;
    if (spec[0] == '.' && (spec[1] == '/' || spec[1] == '.' || !spec[1])) {
        char j[PATHN], n[PATHN], d[PATHN];
        snprintf(d, sizeof d, "%s", imp);
        char *sl = strrchr(d, '/');
        if (sl) *sl = 0; else d[0] = 0;
        snprintf(j, sizeof j, "%s/%s", d, spec);
        int t = normalise(j, n) ? resolve_path(n) : -1;
        if (t >= 0) add_edge(from, t, kind, spec0);
        else { n_unres_rel++; fprintf(unres, "relative\t%s\t%c\t%s\n", imp, kind, spec0); }
        return t;
    }
    /* the package.json that holds the importer (longest directory) */
    const Pkg *own = NULL;
    for (int i = 0; i < npkgs; i++) {
        size_t l = strlen(pkgs[i].dir);
        if (l && !strncmp(imp, pkgs[i].dir, l) && imp[l] == '/' && (!own || l > strlen(own->dir))) own = &pkgs[i];
    }
    if (spec[0] == '#') {
        int hit = 0, t = own ? resolve_key(own, spec, &hit) : -1;
        if (t >= 0) add_edge(from, t, kind, spec0);
        else { n_unres_ws++; fprintf(unres, "hash\t%s\t%c\t%s\n", imp, kind, spec0); }
        return t;
    }
    /* workspace package by name; @/ aliases are reported */
    const Pkg *pk = NULL;
    const char *rest = NULL;
    for (int i = 0; i < npkgs; i++) {
        const char *nm = pkgs[i].name;
        if (!nm || !*nm) continue;
        size_t l = strlen(nm);
        if (!strncmp(spec, nm, l) && (spec[l] == 0 || spec[l] == '/')) {
            /* two packages of one name: prefer the one in the importer's tree */
            int better = !pk || (starts(pkgs[i].dir, "apps/zcode-cli/") == starts(imp, "apps/zcode-cli/"));
            if (better) { pk = &pkgs[i]; rest = spec + l; }
        }
    }
    /* "@/x" is the importing package's own src/x (its tsconfig paths) */
    if (!pk && own && starts(spec, "@/")) {
        char a[PATHN];
        snprintf(a, sizeof a, "%s/src/%s", own->dir, spec + 2);
        int t = resolve_path(a);
        if (t >= 0) { add_edge(from, t, kind, spec0); return t; }
    }
    if (!pk) {
        if (starts(spec, "@zcode/") || starts(spec, "@/") || starts(spec, "~/")) { n_unres_ws++; fprintf(unres, "alias\t%s\t%c\t%s\n", imp, kind, spec0); }
        else n_external++;
        return -1;
    }
    char key[PATHN];
    snprintf(key, sizeof key, "%s%s", ".", rest);
    int hit = 0, t = resolve_key(pk, key, &hit);
    if (t < 0 && !hit) {
        if (!*rest) {
            const char *m[4] = { pk->source_, pk->module_, pk->main_, pk->types_ };
            for (int i = 0; i < 4 && t < 0; i++) if (m[i]) t = resolve_target(pk->dir, m[i]);
            if (t < 0) t = resolve_target(pk->dir, "src/index");
        } else {
            char a[PATHN];
            snprintf(a, sizeof a, ".%s", rest);
            t = resolve_target(pk->dir, a);
            if (t < 0) { snprintf(a, sizeof a, "src%s", rest); t = resolve_target(pk->dir, a); }
        }
    }
    if (t >= 0) add_edge(from, t, kind, spec0);
    else { n_unres_ws++; fprintf(unres, "package\t%s\t%c\t%s\n", imp, kind, spec0); }
    return t;
}

/* ---- lexer ---- */
typedef struct { char t; char *s; } Tok;   /* i ident, s string, p punct */
static Tok *tk; static int ntk, ctk;

static void push(char t, const char *s, size_t n) {
    GROW(tk, ntk, ctk);
    tk[ntk].t = t;
    tk[ntk].s = malloc(n + 1);
    memcpy(tk[ntk].s, s, n);
    tk[ntk].s[n] = 0;
    ntk++;
}

static int regex_may_start(void) {
    if (!ntk) return 1;
    Tok *t = &tk[ntk - 1];
    if (t->t == 's') return 0;
    if (t->t == 'i') {
        static const char *K[] = { "return", "typeof", "case", "of", "in", "delete", "void", "new", "throw", "else", "do", "await", "yield" };
        for (int i = 0; i < 13; i++) if (!strcmp(t->s, K[i])) return 1;
        return 0;
    }
    /* '<' excluded: in .tsx the slash of a closing tag is not a regex */
    return !strchr(")]}<", t->s[0]);
}

static void lex(const char *p) {
    for (int i = 0; i < ntk; i++) free(tk[i].s);
    ntk = 0;
    int depth[128], nd = 0, brace = 0;
    while (*p) {
        char c = *p;
        if (isspace((unsigned char)c)) { p++; continue; }
        if (c == '/' && p[1] == '/') { while (*p && *p != '\n') p++; continue; }
        if (c == '/' && p[1] == '*') { const char *e = strstr(p + 2, "*/"); p = e ? e + 2 : p + strlen(p); continue; }
        if (c == '"' || c == '\'') {
            const char *s = p + 1;
            while (*s && *s != c && *s != '\n') { if (*s == '\\' && s[1]) s++; s++; }
            if (*s == c) { push('s', p + 1, (size_t)(s - p - 1)); p = s + 1; continue; }
            push('p', p, 1); p++; continue;
        }
        if (c == '`' || (c == '}' && nd && brace == depth[nd - 1])) {
            int resumed = c == '}';
            if (resumed) { nd--; push('p', "}", 1); }
            const char *s = p + 1;
            while (*s && *s != '`' && !(*s == '$' && s[1] == '{')) { if (*s == '\\' && s[1]) s++; s++; }
            if (*s == '`') {
                if (!resumed) push('s', p + 1, (size_t)(s - p - 1)); else push('s', "", 0);
                p = s + 1;
            } else if (*s) {
                push('p', "{", 1);
                if (nd < 128) depth[nd++] = brace;
                /* the matching brace is pushed when the template resumes */
                p = s + 2;
            } else p = s;
            continue;
        }
        if (c == '/' && regex_may_start()) {
            const char *s = p + 1;
            int cls = 0;
            while (*s && *s != '\n' && (cls || *s != '/')) {
                if (*s == '\\' && s[1]) s++;
                else if (*s == '[') cls = 1;
                else if (*s == ']') cls = 0;
                s++;
            }
            if (*s == '/') { push('s', "", 0); p = s + 1; while (isalpha((unsigned char)*p)) p++; continue; }
        }
        if (isalnum((unsigned char)c) || c == '_' || c == '$' || (unsigned char)c >= 128) {
            const char *s = p;
            while (isalnum((unsigned char)*s) || *s == '_' || *s == '$' || (unsigned char)*s >= 128) s++;
            push('i', p, (size_t)(s - p));
            p = s;
            continue;
        }
        if (c == '{') brace++;
        if (c == '}') brace--;
        push('p', p, 1);
        p++;
    }
}

static int is(int i, const char *s) { return i >= 0 && i < ntk && tk[i].t != 's' && !strcmp(tk[i].s, s); }
static int str(int i) { return i >= 0 && i < ntk && tk[i].t == 's'; }

static int path_banned(const char *p);

/* ---- symbols: what each file imports by name, exports and declares ---- */
typedef struct { int target; char *name, *local; int type; } Imp;   /* name "*" whole module, "" side effect */
typedef struct { char *name, *orig; int target, type; } Xp;          /* target -1: of this file; name "*": export * */
typedef struct { char *name; int type; } Decl;
typedef struct { Imp *i; int ni, ci; Xp *x; int nx, cx; Decl *d; int nd, cd; int cjs; } Sym;
static Sym *syms;

static void add_imp(int f, int t, const char *name, const char *local, int type) {
    Sym *s = &syms[f];
    GROW(s->i, s->ni, s->ci);
    Imp *m = &s->i[s->ni++];
    m->target = t; m->name = strdup(name); m->local = strdup(local); m->type = type;
}
static void add_xp(int f, const char *name, const char *orig, int target, int type) {
    Sym *s = &syms[f];
    GROW(s->x, s->nx, s->cx);
    Xp *x = &s->x[s->nx++];
    x->name = strdup(name); x->orig = orig ? strdup(orig) : NULL; x->target = target; x->type = type;
}
static void add_decl(int f, const char *name, int type) {
    Sym *s = &syms[f];
    GROW(s->d, s->nd, s->cd);
    s->d[s->nd].name = strdup(name); s->d[s->nd++].type = type;
}
static int ident(int i) { return i >= 0 && i < ntk && tk[i].t == 'i'; }

/* { a, type b as c } starting at the brace; returns the index after '}' */
typedef struct { const char *a, *b; int type; } Item;
static int braces(int j, Item *it, int *n, int max) {
    *n = 0;
    for (j++; j < ntk && !is(j, "}"); j++) {
        if (is(j, ",")) continue;
        int type = 0;
        if (is(j, "type") && (ident(j + 1) || str(j + 1)) && !is(j + 1, "as")) { type = 1; j++; }
        const char *a = tk[j].s, *b = a;
        if (is(j + 1, "as")) { b = tk[j + 2].s; j += 2; }
        if (*n < max) { it[*n].a = a; it[*n].b = b; it[*n].type = type; (*n)++; }
    }
    return j + 1;
}

static void scan_imports(int from) {
    char *src = slurp(files[from].path, NULL);
    lex(src);
    free(src);
    static Item it[2048];
    int n, level = 0;
    /* strings of a ledger file that look like the name of a program file or a package */
    if (files[from].ledger >= 0 && strf) {
        for (int i = 0; i < ntk; i++) {
            const char *s = tk[i].s;
            if (tk[i].t != 's' || !*s || strlen(s) > 200 || strchr(s, '\n')) continue;
            if (is(i - 1, "from") || (is(i - 1, "(") && is(i - 2, "import")) || is(i - 1, "import")) continue;
            if (ends(s, ".js") || ends(s, ".mjs") || ends(s, ".cjs") || ends(s, ".ts") || starts(s, "@zcode/"))
                fprintf(strf, "%s\t%s\n", files[from].path, s);
        }
    }
    for (int i = 0; i < ntk; i++) {
        if (tk[i].t == 'p') {
            if (tk[i].s[0] == '{') level++;
            else if (tk[i].s[0] == '}') level--;
            continue;
        }
        if (tk[i].t != 'i') continue;
        if ((!strcmp(tk[i].s, "exports") && (is(i + 1, ".") || (is(i - 1, ".") && is(i - 2, "module"))))) syms[from].cjs = 1;
        if (is(i - 1, ".")) continue;
        int imp = !strcmp(tk[i].s, "import"), exp = !strcmp(tk[i].s, "export");
        if (imp && str(i + 1)) { int t = resolve_spec(from, tk[i + 1].s, 's'); if (t >= 0) add_imp(from, t, "", "", 0); continue; }
        if (imp && is(i + 1, "(") && str(i + 2)) {
            int ty = is(i - 1, "typeof");
            int t = resolve_spec(from, tk[i + 2].s, ty ? 't' : 'd');
            if (t >= 0) add_imp(from, t, "*", "", ty);
            continue;
        }
        if (imp && is(i + 1, ".")) continue;
        if (!strcmp(tk[i].s, "require") && is(i + 1, "(") && str(i + 2) && is(i + 3, ")")) { int t = resolve_spec(from, tk[i + 2].s, 'r'); if (t >= 0) add_imp(from, t, "*", "", 0); continue; }
        if (!strcmp(tk[i].s, "URL") && is(i - 1, "new") && is(i + 1, "(") && str(i + 2) && tk[i + 2].s[0] == '.' && is(i + 3, ",") && is(i + 4, "import")) {
            resolve_spec(from, tk[i + 2].s, 'u');
            continue;
        }
        /* declarations of the module itself */
        if (!level && !exp && !imp) {
            const char *k = tk[i].s;
            int type = !strcmp(k, "type") || !strcmp(k, "interface");
            if ((type || !strcmp(k, "const") || !strcmp(k, "let") || !strcmp(k, "var") || !strcmp(k, "function") || !strcmp(k, "class") || !strcmp(k, "enum") || !strcmp(k, "namespace")) && !is(i - 1, "export")) {
                int j = i + 1;
                if (is(j, "*")) j++;
                if (ident(j) && (!type || is(j + 1, "=") || is(j + 1, "<") || is(j + 1, "{") || is(j + 1, "extends"))) add_decl(from, tk[j].s, type);
            }
            continue;
        }
        if (imp) {
            int j = i + 1, type = 0, t = -1, first;
            if (is(j, "type") && !is(j + 1, "from") && !is(j + 1, ",")) { type = 1; j++; }
            first = j;
            for (; j < ntk; j++) {
                if (is(j, ";") || is(j, "=") || is(j, "(") || is(j, "import") || is(j, "export")) break;
                if (is(j, "from") && str(j + 1)) { t = resolve_spec(from, tk[j + 1].s, type ? 't' : 's'); break; }
            }
            if (t < 0) continue;
            int end = j;
            for (j = first; j < end; j++) {
                if (is(j, "*") && is(j + 1, "as")) { add_imp(from, t, "*", tk[j + 2].s, type); j += 2; }
                else if (is(j, "{")) {
                    j = braces(j, it, &n, 2048) - 1;
                    for (int k = 0; k < n; k++) add_imp(from, t, it[k].a, it[k].b, type || it[k].type);
                } else if (ident(j)) add_imp(from, t, "default", tk[j].s, type);
            }
            continue;
        }
        if (!exp) continue;
        {
            int j = i + 1, type = 0;
            if (is(j, "type") && (is(j + 1, "{") || is(j + 1, "*"))) { type = 1; j++; }
            if (is(j, "*")) {
                const char *ns = NULL;
                if (is(j + 1, "as")) { ns = tk[j + 2].s; j += 2; }
                if (is(j + 1, "from") && str(j + 2)) {
                    int t = resolve_spec(from, tk[j + 2].s, type ? 't' : 'e');
                    if (t >= 0) add_xp(from, ns ? ns : "*", NULL, t, type);
                }
                continue;
            }
            if (is(j, "{")) {
                j = braces(j, it, &n, 2048);
                if (is(j, "from") && str(j + 1)) {
                    int t = resolve_spec(from, tk[j + 1].s, type ? 't' : 'e');
                    if (t >= 0) for (int k = 0; k < n; k++) add_xp(from, it[k].b, it[k].a, t, type || it[k].type);
                } else for (int k = 0; k < n; k++) add_xp(from, it[k].b, it[k].a, -1, type || it[k].type);
                continue;
            }
            if (level) continue;
            if (is(j, "default")) { add_xp(from, "default", "default", -1, is(j + 1, "interface") || is(j + 1, "type")); add_decl(from, "default", 0); continue; }
            while (is(j, "declare") || is(j, "abstract") || is(j, "async")) j++;
            if (is(j, "const") && is(j + 1, "enum")) j++;
            int isty = is(j, "type") || is(j, "interface");
            j++;
            if (is(j, "*")) j++;
            if (is(j, "{") || is(j, "[")) {
                for (j++; j < ntk && !is(j, "="); j++) if (ident(j) && !is(j + 1, ":")) { add_xp(from, tk[j].s, tk[j].s, -1, 0); add_decl(from, tk[j].s, 0); }
            } else if (ident(j)) {
                add_xp(from, tk[j].s, tk[j].s, -1, isty);
                add_decl(from, tk[j].s, isty);
            }
        }
    }
}

/* ---- the closure by name ---- */
/* level: 0 not reached, 1 types only, 2 code */
static int *nlevel, *nbar, *nparent, *wholev;static char **nwhy;
static int *nq, nqn, nqc, *inq;
static long n_unfound, n_whole_reexport;
static int seed_mode;            /* control run: one seed file instead of the ledger */
static const char *seed_path;

static void need(int f, int level, int parent, const char *name, const char *hops) {
    if (nlevel[f] >= level) return;
    if (files[f].ledger < 0) {
        if (!nlevel[f]) {
            nparent[f] = parent;
            char b[PATHN * 2];
            snprintf(b, sizeof b, "%s\t%s", name, hops);
            nwhy[f] = strdup(b);
        }
        if (path_banned(files[f].path)) { nlevel[f] = level; return; }
    }
    nlevel[f] = level;
    if ((files[f].ledger < 0 || seed_mode) && !inq[f]) { GROW(nq, nqn, nqc); nq[nqn++] = f; inq[f] = 1; }
}

/* the whole module: the file and everything it passes on */
static void need_whole(int f, int level, int parent, const char *name) {
    if (wholev[f] >= level) return;
    wholev[f] = level;
    need(f, level, parent, name, "");
    for (int k = 0; k < syms[f].nx; k++) if (syms[f].x[k].target >= 0) {
        n_whole_reexport++;
        need_whole(syms[f].x[k].target, syms[f].x[k].type ? 1 : level, parent, name);
    }
}

typedef struct { int file, type, whole; } Found;
static int find_name(int f, const char *name, int depth, int *hops, int *nh, Found *out) {
    if (depth > 24) return 0;
    for (int i = 0; i < *nh; i++) if (hops[i] == f) return 0;
    hops[(*nh)++] = f;
    Sym *s = &syms[f];
    for (int k = 0; k < s->nx; k++) {
        Xp *x = &s->x[k];
        if (strcmp(x->name, name)) continue;
        if (x->target >= 0) {
            if (!x->orig) { out->file = x->target; out->type = x->type; out->whole = 1; return 1; }
            if (find_name(x->target, x->orig, depth + 1, hops, nh, out)) { out->type |= x->type; return 1; }
            out->file = x->target; out->type = x->type; out->whole = 1; n_unfound++;
            return 1;
        }
        /* export { a as b } without from: a may be an import of this file */
        for (int j = 0; j < s->ni; j++) if (!strcmp(s->i[j].local, x->orig)) {
            if (!strcmp(s->i[j].name, "*")) { out->file = s->i[j].target; out->type = s->i[j].type; out->whole = 1; return 1; }
            if (find_name(s->i[j].target, s->i[j].name, depth + 1, hops, nh, out)) { out->type |= s->i[j].type | x->type; return 1; }
        }
        int type = x->type;
        for (int j = 0; j < s->nd; j++) if (!strcmp(s->d[j].name, x->orig)) { type |= s->d[j].type; break; }
        out->file = f; out->type = type; out->whole = 0;
        return 1;
    }
    if (strcmp(name, "default")) for (int k = 0; k < s->nx; k++) if (!strcmp(s->x[k].name, "*")) {
        int mark = *nh;
        if (find_name(s->x[k].target, name, depth + 1, hops, nh, out)) { out->type |= s->x[k].type; return 1; }
        *nh = mark;
    }
    if (s->cjs) { out->file = f; out->type = 0; out->whole = 0; return 1; }
    return 0;
}

/* all requirements that file f states, f itself being reached at `level` */
static void expand(int f, int level) {
    Sym *s = &syms[f];
    for (int k = 0; k < s->ni; k++) {
        Imp *m = &s->i[k];
        int lv = m->type ? 1 : level;
        if (!strcmp(m->name, "*")) { need_whole(m->target, lv, f, "(whole module)"); continue; }
        if (!*m->name) { need(m->target, lv, f, "(side effect)", ""); continue; }
        int hops[64], nh = 0;
        Found r;
        if (!find_name(m->target, m->name, 0, hops, &nh, &r)) { n_unfound++; need_whole(m->target, lv, f, m->name); continue; }
        if (r.type) lv = 1;
        char path[PATHN * 2] = "";
        size_t used = 0;
        for (int h = 0; h < nh; h++) {
            if (hops[h] == r.file) continue;
            if (nbar[hops[h]] < lv) nbar[hops[h]] = lv;
            if (used + PATHN < sizeof path) used += (size_t)snprintf(path + used, sizeof path - used, "%s > ", files[hops[h]].path);
        }
        if (r.whole) need_whole(r.file, lv, f, m->name); else need(r.file, lv, f, m->name, path);
    }
}

static void named_closure(void) {
    nlevel = calloc((size_t)nfiles, sizeof *nlevel); nbar = calloc((size_t)nfiles, sizeof *nbar);
    nparent = calloc((size_t)nfiles, sizeof *nparent); wholev = calloc((size_t)nfiles, sizeof *wholev);
    inq = calloc((size_t)nfiles, sizeof *inq); nwhy = calloc((size_t)nfiles, sizeof *nwhy);
    if (seed_mode) {
        int s = find_file(seed_path);
        if (s < 0) { fprintf(stderr, "no seed %s\n", seed_path); exit(2); }
        nlevel[s] = 2;
        expand(s, 2);
    } else {
        for (int i = 0; i < nrows; i++) if (rows[i].file >= 0) { nlevel[rows[i].file] = 2; }
        for (int i = 0; i < nrows; i++) if (rows[i].file >= 0) expand(rows[i].file, 2);
    }
    for (int h = 0; h < nqn; h++) { int f = nq[h]; inq[f] = 0; expand(f, nlevel[f]); }
}

/* a module that declares nothing and only passes names on */
static int pure_barrel(int f) {
    if (syms[f].nd || syms[f].cjs) return 0;
    for (int k = 0; k < syms[f].nx; k++) if (syms[f].x[k].target >= 0) return 1;
    return 0;
}

/* the ledger file, then each file on the way */
static void chain_of(const int *up, int i, char *out, size_t cap) {
    int st[128], n = 0;
    for (int v = i; n < 128; v = up[v]) { st[n++] = v; if (files[v].ledger >= 0) break; }
    out[0] = 0;
    size_t used = 0;
    while (n--) if (used + PATHN < cap) used += (size_t)snprintf(out + used, cap - used, "%s%s", files[st[n]].path, n ? " > " : "");
}

/* ---- ledger ---- */
static char HEADER[1024];
static void load_ledger(const char *path) {
    FILE *f = fopen(path, "r");
    if (!f) { perror(path); exit(2); }
    static char line[8192];
    int first = 1;
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\n")] = 0;
        if (first) { snprintf(HEADER, sizeof HEADER, "%s", line); first = 0; continue; }
        GROW(rows, nrows, crows);
        Row *r = &rows[nrows];
        char *s = strdup(line);
        for (int i = 0; i < 13; i++) {
            r->f[i] = s ? s : "";
            if (s) { char *t = strchr(s, '\t'); if (t) *t++ = 0; s = t; }
        }
        r->file = find_file(r->f[11]);
        if (r->file >= 0) files[r->file].ledger = nrows;
        nrows++;
    }
    fclose(f);
}

/* ---- classification ---- */
static const char *EXCL[5] = { "ui", "desktop", "server", "client", "zcode-server-cli" };

/* package directory of a path, "" when the path is in no package */
static void package_of(const char *p, char *out) {
    const char *s = NULL;
    if (starts(p, "apps/zcode-cli/packages/")) s = strchr(p + 24, '/');
    else if (starts(p, "packages/")) s = strchr(p + 9, '/');
    if (s) snprintf(out, PATHN, "%.*s", (int)(s - p), p);
    else out[0] = 0;
}
static int in_scope(const char *p) {
    char k[PATHN];
    package_of(p, k);
    if (!*k) return 0;
    if (starts(k, "packages/")) for (int i = 0; i < 5; i++) if (!strcmp(k + 9, EXCL[i])) return 0;
    return 1;
}

static int has_dir(const char *p, const char *d) {
    size_t n = strlen(d);
    for (const char *s = p; (s = strstr(s, d)); s++)
        if ((s == p || s[-1] == '/') && s[n] == '/') return 1;
    return 0;
}
static const char *kind_of(const char *p) {
    const char *b = strrchr(p, '/');
    b = b ? b + 1 : p;
    if (has_dir(p, "fixtures") || has_dir(p, "__fixtures__")) return "fixture";
    if (has_dir(p, "test") || has_dir(p, "tests") || has_dir(p, "__tests__") || has_dir(p, "e2e") || strstr(b, ".test.") || strstr(b, ".spec.")) return "test";
    if (has_dir(p, "scripts")) {
        /* In a plugin package, a script is a build script only where the package's own
         * package.json runs it (build*, check-sdk, sync-cache) and it is not part of a skill;
         * every other one is payload the plugin ships. */
        int run_by_package = !strncmp(b, "build", 5) || !strcmp(b, "check-sdk.mjs") || !strcmp(b, "sync-cache.mjs");
        if (strstr(p, "-plugin/") && (has_dir(p, "skills") || !run_by_package)) return "payload-script";
        return "build-script";
    }
    if (strstr(b, ".config.")) return "config";
    return "source";
}

/* ---- banned ---- */
static regex_t re_ci, re_cs, re_path, re_camel;
static void banned_init(void) {
    const char *CI = "feishu|larksuite|weixin|wechat|wecom|zhipu|bigmodel|chatglm|(^|[^a-z0-9])z\\.ai";
    const char *CS = "(^|[^A-Za-z])(Lark|lark|LARK)($|[^a-z])|(^|[^A-Za-z])(zai|Zai|ZAI|ZAi)($|[^a-z])|[a-z](Zai|Lark)($|[^a-z])";
    const char *PA = "feishu|lark|weixin|wechat|wecom|zhipu|bigmodel|(^|[^a-z])z-?ai($|[^a-z])|chatglm";
    if (regcomp(&re_camel, "(^|[^A-Za-z])zai[A-Z]|[a-z]Zai|(^|[^A-Za-z])Zai[A-Z]", REG_EXTENDED | REG_NOSUB) || regcomp(&re_ci, CI,REG_EXTENDED | REG_ICASE | REG_NOSUB) || regcomp(&re_cs, CS, REG_EXTENDED | REG_NOSUB) || regcomp(&re_path, PA, REG_EXTENDED | REG_ICASE | REG_NOSUB)) {
        fprintf(stderr, "bad regex\n");
        exit(2);
    }
}
/* re_camel: zaiProviderAdapter.ts, webZaiOAuthConfig.ts */
static int path_banned(const char *p) { return !regexec(&re_path, p, 0, NULL, 0) || !regexec(&re_camel, p, 0, NULL, 0); }
/* number of matching lines; list receives the first line numbers */
static int text_hits(const char *p, char *list, size_t cap) {
    char *src = slurp(p, NULL);
    int hits = 0, ln = 0;
    size_t used = 0;
    list[0] = 0;
    for (char *s = src; *s;) {
        char *e = strchr(s, '\n');
        if (e) *e = 0;
        ln++;
        if (!regexec(&re_ci, s, 0, NULL, 0) || !regexec(&re_cs, s, 0, NULL, 0)) {
            hits++;
            if (hits <= 8 && used + 16 < cap) used += (size_t)snprintf(list + used, cap - used, "%s%d", used ? "," : "", ln);
        }
        if (!e) break;
        s = e + 1;
    }
    free(src);
    return hits;
}

/* ---- rust path convention ---- */
static void snake(const char *in, size_t n, char *out) {
    size_t o = 0;
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)in[i];
        if (c == '-' || c == '.') { out[o++] = '_'; continue; }
        if (isupper(c)) {
            if (i && in[i - 1] != '-' && (islower((unsigned char)in[i - 1]) || isdigit((unsigned char)in[i - 1]) || (i + 1 < n && islower((unsigned char)in[i + 1]) && isupper((unsigned char)in[i - 1])))) out[o++] = '_';
            out[o++] = (char)tolower(c);
            continue;
        }
        out[o++] = (char)c;
    }
    out[o] = 0;
}
static int reserved(const char *s) {
    static const char *K[] = { "main", "lib", "mod", "impl", "type", "trait", "move", "ref", "use", "match", "loop", "where", "self", "super", "crate", "const", "static", "enum", "struct", "fn", "let", "async", "await", "dyn", "box", "macro", "yield", "in", "as", "if", "for", "while", "return", "pub", "extern", "unsafe" };
    for (size_t i = 0; i < sizeof K / sizeof *K; i++) if (!strcmp(s, K[i])) return 1;
    return 0;
}
static void rust_path(const char *ts, const char *crate, char *out) {
    char pk[PATHN];
    package_of(ts, pk);
    const char *rel = ts + strlen(pk) + 1;
    if (starts(rel, "src/")) rel += 4;
    snprintf(out, PATHN, "crates/%s/src", crate);
    for (;;) {
        const char *sl = strchr(rel, '/');
        size_t n = sl ? (size_t)(sl - rel) : (size_t)(strrchr(rel, '.') - rel);
        char seg[256];
        /* a module name cannot start with a digit: 0020-x.ts is n0020_x.rs */
        int num = isdigit((unsigned char)rel[0]) ? 1 : 0;
        seg[0] = 'n';
        snake(rel, n, seg + num);
        if (reserved(seg)) strcat(seg, "_");
        strcat(out, "/");
        strcat(out, seg);
        if (!sl) {
            /* a file x.ts beside a directory x/ is the module x/x.rs */
            char dir[PATHN];
            snprintf(dir, sizeof dir, "%.*s/", (int)(strrchr(ts, '.') - ts), ts);
            int lo = 0, hi = nfiles;
            while (lo < hi) { int m = (lo + hi) / 2; if (strcmp(files[m].path, dir) < 0) lo = m + 1; else hi = m; }
            if (lo < nfiles && starts(files[lo].path, dir)) { strcat(out, "/"); strcat(out, seg); }
            break;
        }
        rel = sl + 1;
    }
    strcat(out, ".rs");
}
static const char *crate_for(const char *ts) {
    char pk[PATHN], o[PATHN];
    package_of(ts, pk);
    const char *best = "?";
    int bl = -1;
    for (int i = 0; i < nrows; i++) {
        package_of(rows[i].f[11], o);
        if (strcmp(o, pk)) continue;
        int k = 0, last = 0;
        const char *a = ts, *b = rows[i].f[11];
        while (a[k] && a[k] == b[k]) { if (a[k] == '/') last = k; k++; }
        if (last > bl) { bl = last; best = rows[i].f[3]; }
    }
    return best;
}

static FILE *out_open(const char *dir, const char *name) {
    char p[PATHN];
    snprintf(p, sizeof p, "%s/%s", dir, name);
    FILE *f = fopen(p, "w");
    if (!f) { perror(p); exit(2); }
    return f;
}

/* breadth-first closure from the ledger files; origin[] gets the ledger file that leads there */
static void closure(int with_types, int *origin, int *depth, int *via, int *order, int *norder) {
    int *q = malloc(sizeof *q * (size_t)(nfiles + 1)), h = 0, t = 0;
    for (int i = 0; i < nfiles; i++) { origin[i] = -1; depth[i] = 0; }
    for (int i = 0; i < nrows; i++) if (rows[i].file >= 0 && origin[rows[i].file] < 0) { origin[rows[i].file] = rows[i].file; q[t++] = rows[i].file; }
    *norder = 0;
    while (h < t) {
        int u = q[h++];
        for (int k = 0; k < files[u].nout; k++) {
            Edge *e = &edges[files[u].out[k]];
            if (e->kind == 'u' || (!with_types && e->kind == 't')) continue;
            int v = e->to;
            if (origin[v] >= 0 || (files[u].ledger < 0 && path_banned(files[u].path))) continue;
            origin[v] = origin[u];
            via[v] = u;
            depth[v] = depth[u] + 1;
            order[(*norder)++] = v;
            if (!strcmp(kind_of(files[v].path), "source")) q[t++] = v;
        }
    }
    free(q);
}

int main(int argc, char **argv) {
    if (argc < 5) { fprintf(stderr, "usage: ORIGINAL_ROOT LEDGER JQ_PROGRAM OUT_DIR [SCOPE_PREFIX]\n"); return 2; }
    root = argv[1];
    const char *out = argv[4], *only = argc > 5 ? argv[5] : "";
    excluded_f = out_open(out, "excluded-dirs.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    for (int i = 0; i < nfiles; i++) {
        long n;
        char *s = slurp(files[i].path, &n);
        for (long k = 0; k < n; k++) if (s[k] == '\n') files[i].lines++;
        free(s);
    }
    load_packages(argv[3]);
    load_ledger(argv[2]);
    banned_init();
    syms = calloc((size_t)nfiles, sizeof *syms);
    unres = out_open(out, "unresolved.tsv");
    strf = out_open(out, "ledger-strings.tsv");
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    fclose(unres);
    fclose(strf);
    strf = NULL;

    /* control: the closure by name from the program's entry file alone */
    seed_mode = 1;
    seed_path = "apps/zcode-cli/packages/cli/src/main.ts";
    named_closure();
    long c_rows = 0, c_led = 0, c_non = 0, c_non_bar = 0;
    FILE *ctl = out_open(out, "control.tsv");
    fprintf(ctl, "path\tin_ledger_class\treached_from_main\n");
    for (int i = 0; i < nfiles; i++) {
        int got = nlevel[i] || (nbar[i] && pure_barrel(i));
        if (files[i].ledger >= 0 && !strcmp(rows[files[i].ledger].f[1], "PORT")) {
            c_rows++;
            c_led += got || nbar[i];
            if (!got && !nbar[i]) fprintf(ctl, "%s\tPORT\t0\n", files[i].path);
        } else if (files[i].ledger < 0 && got && !path_banned(files[i].path)) {
            c_non++;
            fprintf(ctl, "%s\t\t1\n", files[i].path);
        } else if (files[i].ledger < 0 && nbar[i]) c_non_bar++;
    }
    fclose(ctl);
    seed_mode = 0;
    n_unfound = 0;
    n_whole_reexport = 0;
    named_closure();

    /* distinct ledger importers */
    int *seen = calloc((size_t)nfiles, sizeof *seen), *seen2 = calloc((size_t)nfiles, sizeof *seen2);
    for (int i = 0; i < nfiles; i++) {
        if (files[i].ledger < 0) continue;
        for (int k = 0; k < files[i].nout; k++) {
            Edge *e = &edges[files[i].out[k]];
            if (e->to == i) continue;
            if (e->kind == 'u') { files[e->to].url_by++; continue; }
            if (seen[e->to] != i + 1) { seen[e->to] = i + 1; files[e->to].imported_by++; }
            if (strchr("ste", e->kind) && seen2[e->to] != i + 1) { seen2[e->to] = i + 1; files[e->to].imported_by_stmt++; }
        }
    }

    FILE *f = out_open(out, "edges.tsv");
    for (int i = 0; i < nedges; i++) fprintf(f, "%s\t%c\t%s\t%s\n", files[edges[i].from].path, edges[i].kind, files[edges[i].to].path, edges[i].spec);
    fclose(f);

    f = out_open(out, "census.tsv");
    fprintf(f, "package\tpath\tlines\tkind\tin_ledger\tledger_class\timported_by\n");
    long nc = 0;
    for (int i = 0; i < nfiles; i++) {
        File *x = &files[i];
        if (!in_scope(x->path) || !starts(x->path, only)) continue;
        char pk[PATHN];
        package_of(x->path, pk);
        Row *r = x->ledger >= 0 ? &rows[x->ledger] : NULL;
        fprintf(f, "%s\t%s\t%ld\t%s\t%s\t%s\t%d\n", pk, x->path, x->lines, kind_of(x->path), r ? r->f[0] : "0", r ? r->f[1] : "", x->imported_by);
        /* id 0 is a real row; a non-empty ledger_class tells it from "not in the ledger" */
        nc++;
    }
    fclose(f);

    f = out_open(out, "banned.tsv");
    fprintf(f, "package\tpath\tlines\tkind\thow\thit_lines\tfirst_hits\n");
    char *banned_path = calloc((size_t)nfiles, 1);
    int *hitcount = calloc((size_t)nfiles, sizeof *hitcount);
    for (int i = 0; i < nfiles; i++) {
        File *x = &files[i];
        banned_path[i] = (char)path_banned(x->path);
        if (!in_scope(x->path) || !starts(x->path, only) || x->ledger >= 0) continue;
        char list[256], pk[PATHN];
        int h = text_hits(x->path, list, sizeof list);
        hitcount[i] = h;
        if (!h && !banned_path[i]) continue;
        package_of(x->path, pk);
        fprintf(f, "%s\t%s\t%ld\t%s\t%s\t%d\t%s\n", pk, x->path, x->lines, kind_of(x->path), banned_path[i] ? "by-path" : "in-text", h, list);
    }
    fclose(f);

    int *origin = malloc(sizeof *origin * (size_t)nfiles), *depth = malloc(sizeof *depth * (size_t)nfiles), *order = malloc(sizeof *order * (size_t)nfiles), norder;
    int *vorigin = malloc(sizeof *vorigin * (size_t)nfiles), *vdepth = malloc(sizeof *vdepth * (size_t)nfiles), *vorder = malloc(sizeof *vorder * (size_t)nfiles), nv;
    int *via = malloc(sizeof *via * (size_t)nfiles), *vvia = malloc(sizeof *vvia * (size_t)nfiles);
    closure(0, vorigin, vdepth, vvia, vorder, &nv);
    closure(1, origin, depth, via, order, &norder);
    f = out_open(out, "gaps.tsv");
    fprintf(f, "package\tpath\tlines\tkind\tclass\tfirst_ledger_file\tdepth\tdirect_importers\treach\tbanned\tscope\tneeded_name\tchain\n");
    FILE *pr = out_open(out, "proposed-rows.tsv"), *pb = out_open(out, "proposed-rows-barrel-only.tsv");
    fprintf(pr, "%s\n", HEADER);
    fprintf(pb, "%s\n", HEADER);
    FILE *chk = out_open(out, "check.txt");
    int nprop = 0, nbarrelprop = 0, named_not_in_file_closure = 0;
    char **prop = malloc(sizeof *prop * (size_t)nfiles);
    static char chain[PATHN * 40];
    for (int i = 0; i < nfiles; i++) {
        File *x = &files[i];
        if (x->ledger >= 0) continue;
        int named = nlevel[i] || (nbar[i] && pure_barrel(i));
        if (origin[i] < 0) { if (named) { named_not_in_file_closure++; fprintf(chk, "named but not in file closure: %s\n", x->path); } continue; }
        if (!starts(x->path, only)) continue;
        const char *cls, *reach = vorigin[i] >= 0 ? "value" : "type-only";
        char why[PATHN * 2] = "-";
        const char *hops = "";
        if (banned_path[i]) cls = "banned";
        else if (nlevel[i] && !pure_barrel(i)) cls = nlevel[i] == 2 ? "named-value" : "named-type";
        else if (named) cls = "barrel-file";
        else cls = "barrel-only";
        if (nwhy[i]) {
            snprintf(why, sizeof why, "%s", nwhy[i]);
            char *t = strchr(why, '\t');
            if (t) { *t = 0; hops = t + 1; }
            chain_of(nparent, nparent[i], chain, sizeof chain);
            size_t l = strlen(chain);
            snprintf(chain + l, sizeof chain - l, " > %s%s", hops, x->path);
        } else chain_of(via, i, chain, sizeof chain);
        char pk[PATHN];
        package_of(x->path, pk);
        const char *scope = in_scope(x->path) ? "mine" : (*pk ? "t25" : "outside");
        fprintf(f, "%s\t%s\t%ld\t%s\t%s\t%s\t%d\t%d\t%s\t%s\t%s\t%s\t%s\n", *pk ? pk : "-", x->path, x->lines, kind_of(x->path), cls,
                files[origin[i]].path, depth[i], x->imported_by, reach, banned_path[i] ? "by-path" : (hitcount[i] ? "in-text" : "-"), scope, why, chain);
        if (!in_scope(x->path) || banned_path[i] || strcmp(kind_of(x->path), "source")) continue;
        const char *cr = crate_for(x->path);
        char rp[PATHN];
        rust_path(x->path, cr, rp);
        int only_barrel = !strcmp(cls, "barrel-only");
        fprintf(only_barrel ? pb : pr, "?\tPORT\t%s\t%s\t%ld\t?\t?\t?\t?\t?\ttodo\t%s\t%s\n", !strcmp(cls, "named-type") ? "types" : "", cr, x->lines, x->path, rp);
        if (only_barrel) nbarrelprop++;
        for (int k = 0; k < nrows; k++) if (!strcmp(rows[k].f[12], rp)) fprintf(chk, "COLLISION with ledger row %s: %s <- %s\n", rows[k].f[0], rp, x->path);
        for (int k = 0; k < nprop; k++) if (!strcmp(prop[k], rp)) fprintf(chk, "COLLISION between proposals: %s <- %s\n", rp, x->path);
        prop[nprop++] = strdup(rp);
    }
    fclose(f);
    fclose(pr);
    fclose(pb);

    /* plugin MCP servers: started by the program from the plugin manifest (node dist/...), built from these */
    static const char *SRV[3] = { "apps/zcode-cli/packages/android-emulator-plugin/src/", "apps/zcode-cli/packages/ios-simulator-plugin/src/", "apps/zcode-cli/packages/office-runtime/src/" };
    FILE *ps = out_open(out, "proposed-rows-plugin-servers.tsv");
    fprintf(ps, "%s\n", HEADER);
    for (int i = 0; i < nfiles; i++) {
        File *x = &files[i];
        if (x->ledger >= 0 || !starts(x->path, only) || strcmp(kind_of(x->path), "source")) continue;
        if (!starts(x->path, SRV[0]) && !starts(x->path, SRV[1]) && !starts(x->path, SRV[2])) continue;
        char rp[PATHN];
        rust_path(x->path, "?", rp);
        fprintf(ps, "?\tPORT\t\t?\t%ld\t?\t?\t?\t?\t?\ttodo\t%s\t%s\n", x->lines, x->path, rp);
    }
    fclose(ps);
    fprintf(chk, "SUMMARY names_not_found_taken_as_whole_module %ld reexports_followed_for_whole_module %ld named_not_in_file_closure %d barrel_only_proposals %d\n", n_unfound, n_whole_reexport, named_not_in_file_closure, nbarrelprop);

    /* self checks */
    int missing = 0, linesdiff = 0, rpsame = 0, rpdiff = 0;
    for (int i = 0; i < nrows; i++) {
        Row *r = &rows[i];
        if (r->file < 0) { missing++; fprintf(chk, "ledger ts_path not found: row %s %s\n", r->f[0], r->f[11]); continue; }
        if (atol(r->f[4]) != files[r->file].lines) { linesdiff++; fprintf(chk, "lines differ: row %s ledger %s wc %ld %s\n", r->f[0], r->f[4], files[r->file].lines, r->f[11]); }
        if (in_scope(r->f[11]) && !strcmp(r->f[1], "PORT")) {
            char rp[PATHN];
            rust_path(r->f[11], r->f[3], rp);
            if (!strcmp(rp, r->f[12])) rpsame++;
            else { rpdiff++; fprintf(chk, "convention differs: %s ledger %s rule %s\n", r->f[11], r->f[12], rp); }
        }
    }
    long url = 0;
    for (int i = 0; i < nedges; i++) if (edges[i].kind == 'u') url++;
    fprintf(chk, "SUMMARY files_in_repository %d package_json %d edges %d url_edges %ld external_specs %ld unresolved_relative %ld unresolved_workspace %ld\n", nfiles, npkgs, nedges, url, n_external, n_unres_rel, n_unres_ws);
    fprintf(chk, "SUMMARY census_rows %ld ledger_rows %d ledger_paths_missing %d ledger_lines_differ %d rust_path_rule_same %d rust_path_rule_differs %d proposed_rows %d\n", nc, nrows, missing, linesdiff, rpsame, rpdiff, nprop);
    fprintf(chk, "SUMMARY source_named_files_under_excluded_dirs dist %ld dist-types %ld build %ld coverage %ld\n", skipped_dirs_files[1], skipped_dirs_files[2], skipped_dirs_files[3], skipped_dirs_files[4]);
    fprintf(chk, "SUMMARY control_from_main port_rows %ld reached_by_name %ld files_in_no_row_reached_by_name %ld files_in_no_row_passed_through %ld\n", c_rows, c_led, c_non, c_non_bar);
    fclose(chk);
    printf("done: %d files, %ld census rows, %d edges, %d proposed rows\n", nfiles, nc, nedges, nprop);
    return 0;
}
