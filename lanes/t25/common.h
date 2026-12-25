/* common.h (lane t25, run 8): the ledger's Rust files, their line counts and headers.
 * A file is taken once even if several ledger rows name it (the first row gives id and original).
 * Lines: newlines, plus one for a last line without one (so "more than one line" is lines >= 2). */
#define MAXF 4000

typedef struct {
    char *rust, *crate, *ts, *cls;
    int id, rows, lines, ondisk;
    char **h;      /* header lines, the `//!` and one blank removed */
    int nh, hfirst; /* hfirst: line number of h[0] in the file */
} File;

static File files[MAXF];
static int nfiles, ndisk, nmulti;

static void die(const char *a, const char *b) { fprintf(stderr, "%s%s\n", a, b); exit(1); }

static char *slurp(const char *p, long *len) {
    FILE *f = fopen(p, "rb");
    if (!f) return 0;
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    char *b = malloc(n + 1);
    if (!b || (long)fread(b, 1, n, f) != n) die("read error ", p);
    b[n] = 0;
    fclose(f);
    if (len) *len = n;
    return b;
}

static void take_header(File *F, char *b, long n) {
    int cap = 0, line = 0, in = 0;
    for (long i = 0; i < n; i++) F->lines += b[i] == '\n';
    if (n && b[n - 1] != '\n') F->lines++;
    for (char *p = b; p && *p;) {
        char *e = strchr(p, '\n');
        if (e) *e = 0;
        line++;
        char *t = p;
        while (*t == ' ' || *t == '\t') t++;
        if (!strncmp(t, "//!", 3)) {
            if (!in) { in = 1; F->hfirst = line; }
            t += 3;
            if (*t == ' ') t++;
            if (F->nh == cap) { cap = cap ? cap * 2 : 32; F->h = realloc(F->h, cap * sizeof *F->h); }
            F->h[F->nh++] = strdup(t);
        } else if (in || (*t && strncmp(t, "//", 2) && strncmp(t, "#![", 3))) {
            break;
        }
        p = e ? e + 1 : 0;
    }
}

static int by_rust(const void *a, const void *b) { return strcmp(((const File *)a)->rust, ((const File *)b)->rust); }

static void load_files(const char *repo) {
    char path[1024];
    snprintf(path, sizeof path, "%s/ledger/port.tsv", repo);
    char *b = slurp(path, 0);
    if (!b) die("cannot read ", path);
    int first = 1;
    for (char *p = b; *p;) {
        char *e = strchr(p, '\n');
        if (e) *e = 0;
        if (!first) {
            char *c[13];
            int n = 0;
            for (char *q = p; n < 13; n++) {
                c[n] = q;
                char *t = strchr(q, '\t');
                if (!t) { n++; break; }
                *t = 0;
                q = t + 1;
            }
            if (n != 13) die("ledger row without 13 columns: ", c[0]);
            if (!strncmp(c[12], "crates/", 7)) {
                int k = 0;
                while (k < nfiles && strcmp(files[k].rust, c[12])) k++;
                if (k == nfiles) {
                    if (nfiles == MAXF) die("too many files", "");
                    files[k].rust = c[12]; files[k].crate = c[3]; files[k].ts = c[11]; files[k].id = atoi(c[0]); files[k].cls = c[1]; nfiles++;
                }
                files[k].rows++;
            }
        }
        first = 0;
        p = e ? e + 1 : p + strlen(p);
    }
    qsort(files, nfiles, sizeof files[0], by_rust);
    for (int k = 0; k < nfiles; k++) {
        File *F = &files[k];
        long n;
        snprintf(path, sizeof path, "%s/%s", repo, F->rust);
        char *s = slurp(path, &n);
        if (!s) continue;
        F->ondisk = 1;
        ndisk++;
        take_header(F, s, n);
        if (F->lines >= 2) nmulti++;
        free(s);
    }
}
