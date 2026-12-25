/* The files of the original that neither census.tsv nor gui.tsv lists, and whether a ledger
 * file holds their name.
 *   tcc -Wall -Werror -run outside.c ORIGINAL_ROOT PORT.TSV CENSUS.TSV GUI.TSV ALL.TSV NAMED.TSV
 * Directories node_modules, dist, build, out, coverage, .git are left out; their files are counted.
 * A name is held when it stands in a ledger file (column 12 of PORT.TSV) with no [A-Za-z0-9_.-]
 * before it and no [A-Za-z0-9_-] after it. Names under 8 characters, or held by more than 20
 * ledger files, are AMBIGUOUS. */
#define _GNU_SOURCE
#include <ctype.h>
#include <dirent.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

#define NEX 6
static const char *excl[NEX] = { "node_modules", "dist", "build", "out", "coverage", ".git" };
static long excl_files[NEX], links, others;

typedef struct { char *path; long lines, bytes; int named, first, firstline, same; } File;
typedef struct { char *path, *text; long len; } Led;
static File *fs; static size_t nfs, cfs;
static Led *led; static size_t nled, cled;
static char **listed; static size_t nlisted, clisted;
static const char *root;

static void die(const char *m, const char *a) { fprintf(stderr, "outside: %s %s\n", m, a); exit(1); }
static void *grow(void *p, size_t *cap, size_t n, size_t sz) {
    if (n < *cap) return p;
    *cap = *cap ? *cap * 2 : 1024;
    p = realloc(p, *cap * sz);
    if (!p) die("out of memory", "");
    return p;
}
static char *slurp(const char *path, long *len) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    char *b = malloc((size_t)n + 1);
    if (!b || fread(b, 1, (size_t)n, f) != (size_t)n) die("cannot read", path);
    b[n] = 0;
    fclose(f);
    *len = n;
    return b;
}
static void walk(const char *rel, int ex) {
    char dir[4096];
    snprintf(dir, sizeof dir, "%s/%s", root, rel);
    DIR *d = opendir(dir);
    if (!d) die("cannot open directory", rel);
    struct dirent *e;
    while ((e = readdir(d))) {
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        char sub[4096], full[8192];
        snprintf(sub, sizeof sub, "%s%s%s", rel, *rel ? "/" : "", e->d_name);
        snprintf(full, sizeof full, "%s/%s", root, sub);
        struct stat st;
        if (lstat(full, &st)) die("cannot stat", sub);
        if (S_ISDIR(st.st_mode)) {
            int x = ex;
            for (int i = 0; x < 0 && i < NEX; i++) if (!strcmp(e->d_name, excl[i])) x = i;
            walk(sub, x);
        } else if (ex >= 0) excl_files[ex]++;
        else if (S_ISLNK(st.st_mode)) links++;
        else if (!S_ISREG(st.st_mode)) others++;
        else {
            fs = grow(fs, &cfs, nfs, sizeof *fs);
            File *f = &fs[nfs++];
            memset(f, 0, sizeof *f);
            f->path = strdup(sub);
            f->bytes = st.st_size;
            f->first = -1;
        }
    }
    closedir(d);
}
/* the column `want` (1-based) of every line of a tab-separated file, header left out */
static void column(const char *path, int want, void (*take)(const char *)) {
    long n;
    char *b = slurp(path, &n), *save = NULL;
    if (!b) die("cannot read", path);
    int row = 0;
    for (char *l = strtok_r(b, "\n", &save); l; l = strtok_r(NULL, "\n", &save)) {
        if (!row++) continue;
        char *p = l;
        for (int c = 1; p && c < want; c++) { p = strchr(p, '\t'); if (p) p++; }
        if (!p) die("short row in", path);
        char *t = strchr(p, '\t');
        if (t) *t = 0;
        take(p);
    }
    free(b);
}
static void take_listed(const char *s) {
    listed = grow(listed, &clisted, nlisted, sizeof *listed);
    listed[nlisted++] = strdup(s);
}
static long missing_led;
static void take_led(const char *s) {
    char full[8192];
    long n;
    snprintf(full, sizeof full, "%s/%s", root, s);
    char *t = slurp(full, &n);
    if (!t) { missing_led++; return; }
    led = grow(led, &cled, nled, sizeof *led);
    led[nled].path = strdup(s);
    led[nled].text = t;
    led[nled++].len = n;
}
static int cmps(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }
static const char *base(const char *p) { const char *b = strrchr(p, '/'); return b ? b + 1 : p; }
static int cmpname(const void *a, const void *b) {
    const File *x = a, *y = b;
    int c = strcmp(base(x->path), base(y->path));
    return c ? c : strcmp(x->path, y->path);
}
static int cmppath(const void *a, const void *b) { return strcmp(((const File *)a)->path, ((const File *)b)->path); }
static int cmpsize(const void *a, const void *b) {
    const File *x = a, *y = b;
    return x->bytes < y->bytes ? 1 : x->bytes > y->bytes ? -1 : strcmp(x->path, y->path);
}
static int word(int c) { return isalnum(c) || c == '_' || c == '-'; }
static long hit(const Led *l, const char *name, size_t n) {
    const char *p = l->text, *end = l->text + l->len, *q;
    while ((q = memmem(p, (size_t)(end - p), name, n))) {
        int before = q == l->text ? 0 : (unsigned char)q[-1];
        int after = q + n >= end ? 0 : (unsigned char)q[n];
        if (!word(before) && before != '.' && !word(after)) return q - l->text;
        p = q + 1;
    }
    return -1;
}
static void count_lines(File *f) {
    char full[8192];
    long n;
    snprintf(full, sizeof full, "%s/%s", root, f->path);
    char *t = slurp(full, &n);
    if (!t) die("cannot read", f->path);
    if (memchr(t, 0, n < 8192 ? (size_t)n : 8192)) f->lines = -1; /* binary */
    else {
        for (long i = 0; i < n; i++) if (t[i] == '\n') f->lines++;
        if (n && t[n - 1] != '\n') f->lines++;
    }
    free(t);
}
static void top_of(const char *p, char *out, size_t cap) {
    int parts = 1;
    if (!strncmp(p, "apps/zcode-cli/", 15)) parts = 3;
    else if (!strncmp(p, "apps/", 5) || !strncmp(p, "packages/", 9)) parts = 2;
    const char *s = p, *cut = NULL;
    for (int i = 0; i < parts; i++) {
        const char *t = strchr(s, '/');
        if (!t) break;
        cut = t;
        s = t + 1;
    }
    if (!cut) snprintf(out, cap, "(root)");
    else snprintf(out, cap, "%.*s", (int)(cut - p), p);
}
static const char *ext_of(const char *p) {
    const char *b = base(p), *d = strrchr(b, '.');
    return d && d != b ? d + 1 : "(none)";
}
static int in_package(const char *p) {
    const char *s = NULL;
    if (!strncmp(p, "packages/", 9)) s = p + 9;
    else if (!strncmp(p, "apps/zcode-cli/packages/", 24)) s = p + 24;
    return s && strchr(s, '/');
}
static const char *mark(const File *f) {
    if (strlen(base(f->path)) < 8 || f->named > 20) return "AMBIGUOUS";
    return f->named ? "NAMED" : "NOT-NAMED";
}
static void row(FILE *o, const File *f) {
    char top[512];
    top_of(f->path, top, sizeof top);
    fprintf(o, "%s\t%s\t", top, f->path);
    if (f->lines < 0) fprintf(o, "binary");
    else fprintf(o, "%ld", f->lines);
    fprintf(o, "\t%ld\t%s\t%s\t%d\t%d\t%s\t%d\t%s\n", f->bytes, ext_of(f->path), in_package(f->path) ? "yes" : "no",
            f->same, f->named, f->first < 0 ? "-" : led[f->first].path, f->firstline, mark(f));
}
int main(int argc, char **argv) {
    if (argc != 7) die("usage:", "ORIGINAL_ROOT PORT CENSUS GUI ALL NAMED");
    root = argv[1];
    column(argv[3], 2, take_listed);
    column(argv[4], 2, take_listed);
    column(argv[2], 12, take_led);
    qsort(listed, nlisted, sizeof *listed, cmps);
    walk("", -1);
    size_t walked = nfs, k = 0;
    for (size_t i = 0; i < nfs; i++) {
        char *p = fs[i].path;
        if (!bsearch(&p, listed, nlisted, sizeof *listed, cmps)) fs[k++] = fs[i];
    }
    nfs = k;
    qsort(fs, nfs, sizeof *fs, cmpname);
    for (size_t i = 0, j; i < nfs; i = j) {
        const char *name = base(fs[i].path);
        for (j = i + 1; j < nfs && !strcmp(base(fs[j].path), name); j++) {}
        for (size_t x = i; x < j; x++) fs[x].same = (int)(j - i);
        size_t n = strlen(name);
        for (size_t l = 0; l < nled; l++) {
            long at = hit(&led[l], name, n);
            if (at < 0) continue;
            int line = 1;
            for (long c = 0; c < at; c++) if (led[l].text[c] == '\n') line++;
            for (size_t x = i; x < j; x++) {
                if (!strcmp(fs[x].path, led[l].path)) continue;
                fs[x].named++;
                if (fs[x].first < 0) { fs[x].first = (int)l; fs[x].firstline = line; }
            }
        }
    }
    for (size_t i = 0; i < nfs; i++) count_lines(&fs[i]);
    const char *head = "top\tpath\tlines\tbytes\text\tin_package\tsame_name\tnamed_by\tfirst_ledger_file\tfirst_line\tmark\n";
    FILE *all = fopen(argv[5], "w"), *named = fopen(argv[6], "w");
    if (!all || !named) die("cannot write", "output");
    fputs(head, all);
    fputs(head, named);
    qsort(fs, nfs, sizeof *fs, cmppath);
    for (size_t i = 0; i < nfs; i++) row(all, &fs[i]);
    qsort(fs, nfs, sizeof *fs, cmpsize);
    size_t nn = 0;
    for (size_t i = 0; i < nfs; i++) if (!strcmp(mark(&fs[i]), "NAMED")) { row(named, &fs[i]); nn++; }
    if (fclose(all) || fclose(named)) die("cannot close", "output");
    printf("walked %zu  listed-paths %zu  outside %zu  named %zu  ledger-files %zu  ledger-missing %ld\n",
           walked, nlisted, nfs, nn, nled, missing_led);
    printf("subtracted %zu  symlinks %ld  other %ld\n", walked - nfs, links, others);
    for (int i = 0; i < NEX; i++) printf("left out %s: %ld files\n", excl[i], excl_files[i]);
    return 0;
}
