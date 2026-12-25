/* Run 7, deliverable 2: who calls each candidate function, and which crate
 * depends on which.
 *   tcc -Wall -Werror -run fncalls.c REPO LANE_DIR
 * Reads  LANE_DIR/fn-candidates.tsv, REPO/crates/NAME/src (every .rs) and
 *        REPO/crates/NAME/Cargo.toml.
 * Writes LANE_DIR/fn-calls.tsv, LANE_DIR/crate-deps.tsv.
 * A CALL SITE of a function `name` of module `m` (the file's stem; the folder
 * for index.rs, mod.rs, lib.rs) is, with comments and string bodies blanked:
 *   in its own file      `name(` or `self::name(`
 *   with a `use` of it   `name(` (or the `as` alias), if the file has no fn of that name
 *   anywhere             `m::name(` whose earlier segments agree with its crate
 * and the same through one `pub use` of it. Method calls (`.name(`) and the
 * function handed over as a value are NOT counted: the count rests on names and
 * paths, not on a compile. `test`: the call stands after `#[cfg(test)]` or in a
 * tests directory. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include <dirent.h>
#include <sys/stat.h>

typedef struct { char *path, *code; char crate[48], stem[80], parent[80]; size_t test_at; } Src;
typedef struct {
    char family[24], crate[48], file[256], name[80], stem[80], parent[80], vis[12];
    int line, calls, tests, nby;
    struct { char crate[48]; int n, t; } by[32];
    char alias_stem[6][80], alias_crate[6][48];
    int nalias;
} Fn;
static Src *src;
static int nsrc, csrc;
static Fn fn[400];
static int nfn;

static void die(const char *m, const char *a) { fprintf(stderr, "fncalls: %s %s\n", m, a); exit(2); }
static int idc(char c) { return isalnum((unsigned char)c) || c == '_'; }
static char *slurp(const char *p) {
    FILE *f = fopen(p, "rb");
    if (!f) die("cannot read", p);
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    rewind(f);
    char *t = malloc((size_t)n + 1);
    if (!t || fread(t, 1, (size_t)n, f) != (size_t)n) die("short read", p);
    t[n] = 0;
    fclose(f);
    return t;
}
static void blank(char *t) {
    size_t i = 0;
#define B(k) do { if (t[k] != '\n') t[k] = ' '; } while (0)
    while (t[i]) {
        if (t[i] == '/' && t[i + 1] == '/') { while (t[i] && t[i] != '\n') { B(i); i++; } continue; }
        if (t[i] == '/' && t[i + 1] == '*') {
            while (t[i] && !(t[i] == '*' && t[i + 1] == '/')) { B(i); i++; }
            if (t[i]) { B(i); B(i + 1); i += 2; }
            continue;
        }
        if (t[i] == 'r' && (i == 0 || !idc(t[i - 1]) || t[i - 1] == 'b') && (t[i + 1] == '"' || t[i + 1] == '#')) {
            size_t j = i + 1;
            int h = 0;
            while (t[j] == '#') { h++; j++; }
            if (t[j] == '"') {
                for (j++; t[j]; j++) {
                    if (t[j] == '"') { int k = 0; while (k < h && t[j + 1 + k] == '#') k++; if (k == h) break; }
                    B(j);
                }
                i = t[j] ? j + 1 + (size_t)h : j;
                continue;
            }
        }
        if (t[i] == '"') {
            for (i++; t[i] && t[i] != '"'; i++) {
                if (t[i] == '\\' && t[i + 1]) { B(i); i++; }
                B(i);
            }
            if (t[i]) i++;
            continue;
        }
        if (t[i] == '\'') {                       /* char literal, not a lifetime */
            if (t[i + 1] == '\\') { size_t j = i + 2; while (t[j] && t[j] != '\'') j++; if (t[j] == '\'' && j - i < 12) { for (size_t k = i + 1; k < j; k++) B(k); i = j + 1; continue; } }
            else if (t[i + 1] && t[i + 2] == '\'') { B(i + 1); i += 3; continue; }
        }
        i++;
    }
#undef B
}
static int cmp(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }
static void add_src(const char *repo, const char *rel) {
    if (nsrc == csrc) { csrc = csrc ? csrc * 2 : 1024; src = realloc(src, (size_t)csrc * sizeof *src); }
    Src *s = &src[nsrc++];
    char p[4200];
    snprintf(p, sizeof p, "%s/%s", repo, rel);
    s->path = strdup(rel);
    s->code = slurp(p);
    const char *t = strstr(s->code, "#[cfg(test)]");
    s->test_at = strstr(rel, "/tests/") ? 0 : t ? (size_t)(t - s->code) : (size_t)-1;
    blank(s->code);
    snprintf(s->crate, sizeof s->crate, "%.*s", (int)strcspn(rel + 7, "/"), rel + 7);
    char tmp[2048];
    snprintf(tmp, sizeof tmp, "%s", rel);
    char *base = strrchr(tmp, '/');
    *base++ = 0;
    char *dir = strrchr(tmp, '/');
    dir = dir ? dir + 1 : tmp;
    base[strlen(base) - 3] = 0;
    if (!strcmp(base, "index") || !strcmp(base, "mod") || !strcmp(base, "lib")) {
        snprintf(s->stem, sizeof s->stem, "%s", dir);
        char *up = strrchr(tmp, '/');
        if (up) *up = 0;
        up = strrchr(tmp, '/');
        snprintf(s->parent, sizeof s->parent, "%s", up ? up + 1 : "");
    } else {
        snprintf(s->stem, sizeof s->stem, "%s", base);
        snprintf(s->parent, sizeof s->parent, "%s", dir);
    }
}
static void walk(const char *repo, const char *rel) {
    char p[4200];
    snprintf(p, sizeof p, "%s/%s", repo, rel);
    DIR *d = opendir(p);
    if (!d) return;
    char *e[2000];
    int n = 0;
    struct dirent *x;
    while ((x = readdir(d)) && n < 2000)
        if (x->d_name[0] != '.' && strcmp(x->d_name, "target")) e[n++] = strdup(x->d_name);
    closedir(d);
    qsort(e, (size_t)n, sizeof *e, cmp);
    for (int i = 0; i < n; i++) {
        char r[2048];
        snprintf(r, sizeof r, "%s/%s", rel, e[i]);
        snprintf(p, sizeof p, "%s/%s", repo, r);
        struct stat st;
        if (!stat(p, &st)) {
            if (S_ISDIR(st.st_mode)) walk(repo, r);
            else if (strlen(r) > 3 && !strcmp(r + strlen(r) - 3, ".rs") && (strstr(r, "/src/") || strstr(r, "/tests/"))) add_src(repo, r);
        }
        free(e[i]);
    }
}
static void crate_ident(const char *crate, char *o) {
    int i = 0;
    for (; crate[i] && i < 47; i++) o[i] = crate[i] == '-' ? '_' : crate[i];
    o[i] = 0;
}
/* does a path `segs` (ending just before the module segment) fit a module of `crate` with `parent` */
static int fits(const char *segs, const char *crate, const char *parent, const char *from_crate) {
    char first[64] = "", last[64] = "";
    const char *s = segs;
    while (*s) {
        char w[64];
        int n = 0;
        while (idc(*s) && n < 63) w[n++] = *s++;
        w[n] = 0;
        while (*s == ':') s++;
        if (!n) break;
        if (!*first) snprintf(first, sizeof first, "%s", w);
        snprintf(last, sizeof last, "%s", w);
    }
    char id[64];
    crate_ident(crate, id);
    if (!strncmp(first, "zc_", 3) || !strcmp(first, "polybius") || !strcmp(first, "xksm")) {
        if (strcmp(first, id)) return 0;
    } else if (!strcmp(first, "crate") || !strcmp(first, "super") || !strcmp(first, "self") || !*first) {
        if (strcmp(crate, from_crate)) return 0;
    }
    if (*last && strcmp(last, "crate") && strcmp(last, "super") && strcmp(last, "self") && strcmp(last, id) && strcmp(last, parent)) return 0;
    return 1;
}
/* the `use` statements of a file: does one bind `name` of (stem of crate)? alias out */
static int used_from(const Src *s, const char *name, const char *stem, const char *crate, const char *parent, char *alias, int *is_pub) {
    size_t sl = strlen(stem), nl = strlen(name);
    for (const char *u = s->code; (u = strstr(u, "use ")); u += 4) {
        if (u > s->code && idc(u[-1])) continue;
        const char *end = strchr(u, ';');
        if (!end) break;
        const char *b = u + 4;
        for (const char *m = b; (m = strstr(m, stem)) && m < end; m += sl) {
            if ((m > b && idc(m[-1])) || strncmp(m + sl, "::", 2)) continue;
            /* the path in front of the module: back to the start of its group */
            const char *st = m;
            while (st > b && (idc(st[-1]) || st[-1] == ':')) st--;
            char segs[300];
            if (st > b) {                          /* inside a `{` group: prefix of the statement */
                const char *br = b;
                while (br < end && *br != '{') br++;
                snprintf(segs, sizeof segs, "%.*s%.*s", (int)(br < m ? br - b : 0), b, (int)(m - st), st);
            } else snprintf(segs, sizeof segs, "%.*s", (int)(m - st), st);
            if (!fits(segs, crate, parent, s->crate)) continue;
            const char *a = m + sl + 2, *ae = a;
            if (*a == '{') { int d = 0; while (ae < end) { if (*ae == '{') d++; if (*ae == '}' && --d == 0) break; ae++; } }
            else while (ae < end && *ae != ',' && *ae != '}') ae++;
            const char *found = NULL;
            if (*a == '*') found = a;
            for (const char *w = a; !found && (w = strstr(w, name)) && w < ae; w += nl)
                if ((w == a || !idc(w[-1])) && !idc(w[nl]) && strncmp(w + nl, "::", 2)) found = w;
            if (!found) continue;
            snprintf(alias, 80, "%s", name);
            if (*found != '*') {
                const char *x = found + nl;
                while (isspace((unsigned char)*x)) x++;
                if (!strncmp(x, "as ", 3)) sscanf(x + 3, "%79[A-Za-z0-9_]", alias);
            }
            if (is_pub) *is_pub = u - s->code >= 4 && !strncmp(u - 4, "pub ", 4);
            return 1;
        }
    }
    return 0;
}
static int has_fn(const Src *s, const char *name) {
    size_t n = strlen(name);
    for (const char *p = s->code; (p = strstr(p, "fn ")); p += 3)
        if ((p == s->code || !idc(p[-1])) && !strncmp(p + 3, name, n) && !idc(p[3 + n])) return 1;
    return 0;
}
static void tally(Fn *f, const Src *s, size_t at) {
    int test = at >= s->test_at;
    int i = 0;
    while (i < f->nby && strcmp(f->by[i].crate, s->crate)) i++;
    if (i == f->nby) { snprintf(f->by[i].crate, sizeof f->by[i].crate, "%s", s->crate); f->nby++; }
    if (test) { f->tests++; f->by[i].t++; }
    else { f->calls++; f->by[i].n++; }
}
static void count(Fn *f, Src *s) {
    int own = !strcmp(s->path, f->file);
    char bare[80] = "";
    if (own) snprintf(bare, sizeof bare, "%s", f->name);
    else if (!has_fn(s, f->name)) {
        if (!used_from(s, f->name, f->stem, f->crate, f->parent, bare, NULL))
            for (int a = 0; a < f->nalias; a++)
                if (used_from(s, f->name, f->alias_stem[a], f->alias_crate[a], "", bare, NULL)) break;
    }
    const char *names[2] = { f->name, bare };
    for (int v = 0; v < 2; v++) {
        const char *nm = names[v];
        if (!*nm || (v == 1 && !strcmp(nm, f->name) && 0)) continue;
        size_t n = strlen(nm);
        for (const char *p = s->code; (p = strstr(p, nm)); p += n) {
            if ((p > s->code && idc(p[-1])) || idc(p[n])) continue;
            const char *a = p + n;
            while (isspace((unsigned char)*a)) a++;
            if (*a != '(') continue;
            int qualified = p - s->code >= 2 && p[-1] == ':' && p[-2] == ':';
            if (v == 1) {                        /* bare */
                if (qualified) {
                    if (!(own && p - s->code >= 6 && !strncmp(p - 6, "self::", 6))) continue;
                } else {
                    if (p > s->code && p[-1] == '.') continue;
                    if (p - s->code >= 3 && !strncmp(p - 3, "fn ", 3)) continue;
                }
            } else {                             /* qualified */
                if (!qualified) continue;
                const char *m = p - 2, *me = m;
                while (m > s->code && idc(m[-1])) m--;
                char seg[80];
                snprintf(seg, sizeof seg, "%.*s", (int)(me - m), m);
                const char *st = m;
                while (st > s->code && (idc(st[-1]) || st[-1] == ':')) st--;
                char segs[300];
                snprintf(segs, sizeof segs, "%.*s", (int)(m - st), st);
                int hit = !strcmp(seg, f->stem) && fits(segs, f->crate, f->parent, s->crate);
                for (int k = 0; !hit && k < f->nalias; k++)
                    hit = !strcmp(seg, f->alias_stem[k]) && fits(segs, f->alias_crate[k], "", s->crate);
                if (!hit) continue;
            }
            tally(f, s, (size_t)(p - s->code));
        }
    }
}
int main(int argc, char **argv) {
    if (argc != 3) return 2;
    const char *repo = argv[1], *lane = argv[2];
    char p[4200];
    walk(repo, "crates");
    snprintf(p, sizeof p, "%s/fn-candidates.tsv", lane);
    char *t = slurp(p);
    for (char *l = strchr(t, '\n'); l && *++l; ) {
        char *e = strchr(l, '\n');
        if (e) *e = 0;
        char *f[10];
        int n = 0;
        for (char *s = l; s && n < 10;) { f[n++] = s; s = strchr(s, '\t'); if (s) *s++ = 0; }
        l = e;
        if (n < 9) die("candidate row", "");
        int line = atoi(f[4]), dup = 0;
        for (int i = 0; i < nfn; i++) if (fn[i].line == line && !strcmp(fn[i].file, f[3])) dup = 1;
        if (dup) continue;
        Fn *x = &fn[nfn++];
        snprintf(x->family, sizeof x->family, "%s", f[0]);
        snprintf(x->crate, sizeof x->crate, "%s", f[2]);
        snprintf(x->file, sizeof x->file, "%s", f[3]);
        x->line = line;
        snprintf(x->vis, sizeof x->vis, "%s", f[6]);
        const char *k = strstr(f[8], "fn ");
        sscanf(k + 3, "%79[A-Za-z0-9_]", x->name);
        for (int i = 0; i < nsrc; i++)
            if (!strcmp(src[i].path, x->file)) { strcpy(x->stem, src[i].stem); strcpy(x->parent, src[i].parent); }
    }
    for (int k = 0; k < nfn; k++) {
        Fn *f = &fn[k];
        if (!strcmp(f->vis, "private")) {
            for (int i = 0; i < nsrc; i++) if (!strcmp(src[i].path, f->file)) count(f, &src[i]);
            continue;
        }
        for (int i = 0; i < nsrc; i++) {
            char alias[80];
            int pub = 0;
            if (strcmp(src[i].path, f->file) && used_from(&src[i], f->name, f->stem, f->crate, f->parent, alias, &pub) && pub && f->nalias < 6) {
                strcpy(f->alias_stem[f->nalias], src[i].stem);
                strcpy(f->alias_crate[f->nalias], src[i].crate);
                f->nalias++;
            }
        }
        for (int i = 0; i < nsrc; i++) count(f, &src[i]);
    }
    snprintf(p, sizeof p, "%s/fn-calls.tsv", lane);
    FILE *o = fopen(p, "wb");
    if (!o) die("cannot write", p);
    fprintf(o, "file\tline\tname\tvis\tcalls\ttest_calls\tcalls_by_crate\treexports\n");
    for (int k = 0; k < nfn; k++) {
        Fn *f = &fn[k];
        fprintf(o, "%s\t%d\t%s\t%s\t%d\t%d\t", f->file, f->line, f->name, f->vis, f->calls, f->tests);
        for (int i = 0; i < f->nby; i++)
            fprintf(o, "%s%s %d%s", i ? ", " : "", f->by[i].crate, f->by[i].n, f->by[i].t ? "+t" : "");
        if (!f->nby) fprintf(o, "-");
        fprintf(o, "\t%d\n", f->nalias);
    }
    fclose(o);
    /* crate dependencies */
    snprintf(p, sizeof p, "%s/crate-deps.tsv", lane);
    o = fopen(p, "wb");
    if (!o) die("cannot write", p);
    fprintf(o, "crate\tport_crates_it_depends_on\n");
    snprintf(p, sizeof p, "%s/crates", repo);
    DIR *d = opendir(p);
    char *e[100];
    int n = 0;
    struct dirent *x;
    while (d && (x = readdir(d)) && n < 100) if (x->d_name[0] != '.') e[n++] = strdup(x->d_name);
    qsort(e, (size_t)n, sizeof *e, cmp);
    for (int i = 0; i < n; i++) {
        snprintf(p, sizeof p, "%s/crates/%s/Cargo.toml", repo, e[i]);
        char *m = slurp(p);
        fprintf(o, "%s\t", e[i]);
        int in = 0, any = 0;
        for (char *l = m; l && *l;) {
            char *nl = strchr(l, '\n');
            if (nl) *nl++ = 0;
            if (*l == '[') in = !strcmp(l, "[dependencies]");
            else if (in && (!strncmp(l, "zc-", 3) || !strncmp(l, "xksm", 4) || !strncmp(l, "polybius", 8))) {
                fprintf(o, "%s%.*s", any ? " " : "", (int)strcspn(l, " =."), l);
                any = 1;
            }
            l = nl;
        }
        fprintf(o, "%s\n", any ? "" : "-");
    }
    fclose(o);
    printf("sources %d functions %d\n", nsrc, nfn);
    return 0;
}
