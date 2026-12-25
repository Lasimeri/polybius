/* truth.c (lane t25, run 9): IS EACH "NOT PORTED" / "WAITS ON" SENTENCE STILL TRUE.
 * Run: tcc -Wall -Werror -run truth.c REPO LANE_DIR LANE_LIST_DIR COMMIT ORIGINAL_ROOT
 * Importers: relative `from` / `import(` specifiers of the originals of the ledger rows (read by the
 * tool); package specifiers are not resolved.
 * Reads LANE_DIR/OPEN-REGISTER.tsv (kinds WAITS_ON_FILE, NOT_PORTED), LANE_DIR/OPEN-BODY.tsv (rows whose
 * words hold "not ported" or "waits on"), REPO/ledger/port.tsv, every .rs file under REPO/crates,
 * LANE_DIR/imports.tsv, the lists t18, t23, t26 of LANE_LIST_DIR, and the two tables of the lane:
 *   truth-subjects.tsv  id TAB names : the names the sentence itself says are not here (chosen by the lane
 *                       from the sentence's words; `-` = the sentence has no item that a search can decide).
 *   truth-verdicts.tsv  id TAB verdict TAB place TAB what was seen : verdicts by a Read.
 * Writes LANE_DIR/OPEN-TRUTH.tsv (one row per sentence) and LANE_DIR/truth-review.txt (for the reads).
 *
 * THE ROW ID: R<line of OPEN-REGISTER.tsv> or B<line of OPEN-BODY.tsv>.
 * THE SENTENCE TODAY: it is looked for again in its file (its ASCII start, comment marks and line breaks
 * taken out). Not found: GONE.
 * NAMED FILE: the register's waits_on column, else a .ts .tsx .js .mjs .rs token of the sentence that is not
 * the file's own; looked up in ledger columns 12 and 13 by path suffix (of several, the one in the
 * sentence's own original directory; else ambiguous and not used). Its lines are counted.
 * NAMES: identifiers in backquotes and, outside them, words with a case hump or an underscore; a stoplist
 * of language and product words. A backquoted single lower-case word is WEAK and counts only if the lane's
 * subject table names it. A name is compared with case and underscores dropped (so both spellings).
 * SEARCH: code lines only (comments and string contents removed), test modules (from `#[cfg(test)]`
 * with `mod` behind it to the end of the file) and tests/ directories left out. DEFINITION: the word after
 * fn struct enum const static mod type trait macro_rules, or a field or variant at the start of a line.
 * THE VERDICT OF THE TOOL, the first rule that holds:
 *   GONE        the sentence no longer stands in the file.
 *   STILL_TRUE  a named file is one line long                                         (rule file)
 *   STILL_TRUE  no names, and the sentence's own file holds no line of code          (rule own-empty)
 *   STILL_TRUE  names, and none of them stands in any code line                      (rule nowhere)
 *   STALE       names, and EVERY one of them has a definition (in the named file if it has one there,
 *               else the first in path order)                                        (rule defined)
 *   PARTLY      some names found and some not, or found only as a use, or a named file with content and
 *               no names                                                             (needs a read)
 *   NO_NAME     neither a file nor an item                                           (needs a read)
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include <dirent.h>
#include <sys/stat.h>

static void die(const char *a, const char *b) { fprintf(stderr, "%s%s\n", a, b); exit(1); }
static char *slurp(const char *p) {
    FILE *f = fopen(p, "rb");
    if (!f) return 0;
    fseek(f, 0, SEEK_END); long n = ftell(f); fseek(f, 0, SEEK_SET);
    char *b = malloc(n + 1);
    if (!b || (long)fread(b, 1, n, f) != n) die("read error ", p);
    b[n] = 0; fclose(f);
    return b;
}
static char *need(const char *p) { char *b = slurp(p); if (!b) die("cannot read ", p); return b; }
/* lines of a buffer; returns count */
static int split_lines(char *b, char ***out) {
    int n = 0, cap = 0; char **v = 0;
    for (char *p = b; *p;) {
        if (n == cap) { cap = cap ? cap * 2 : 256; v = realloc(v, cap * sizeof *v); }
        v[n++] = p;
        char *e = strchr(p, '\n');
        if (!e) break;
        *e = 0; p = e + 1;
    }
    *out = v; return n;
}
static int split_tabs(char *l, char **c, int max) {
    int n = 0;
    while (n < max) { c[n++] = l; char *t = strchr(l, '\t'); if (!t) break; *t = 0; l = t + 1; }
    for (int i = n; i < max; i++) c[i] = "";
    return n;
}
static int wordc(int c) { return isalnum(c) || c == '_'; }
static void norm(const char *s, char *o, size_t cap) {
    size_t k = 0;
    for (; *s && k + 1 < cap; s++) if (*s != '_') o[k++] = tolower((unsigned char)*s);
    o[k] = 0;
}

/* ---------- the Rust files of the port ---------- */
typedef struct { char *path; char **l; int nl; int lines, code, test_from; } Rs;
static Rs *rs; static int nrs, crs;
static const char *repo;

static void walk(const char *rel) {
    char p[1024]; snprintf(p, sizeof p, "%s/%s", repo, rel);
    DIR *d = opendir(p);
    if (!d) return;
    struct dirent *e;
    while ((e = readdir(d))) {
        if (e->d_name[0] == '.' || !strcmp(e->d_name, "target")) continue;
        char r[1024], full[2048]; snprintf(r, sizeof r, "%s/%s", rel, e->d_name);
        snprintf(full, sizeof full, "%s/%s", repo, r);
        struct stat st;
        if (stat(full, &st)) continue;
        if (S_ISDIR(st.st_mode)) walk(r);
        else if (strlen(r) > 3 && !strcmp(r + strlen(r) - 3, ".rs")) {
            if (nrs == crs) { crs = crs ? crs * 2 : 1024; rs = realloc(rs, crs * sizeof *rs); }
            memset(&rs[nrs], 0, sizeof rs[0]); rs[nrs++].path = strdup(r);
        }
    }
    closedir(d);
}
static int cmprs(const void *a, const void *b) { return strcmp(((const Rs *)a)->path, ((const Rs *)b)->path); }
static int find_rs(const char *path) {
    Rs key; key.path = (char *)path;
    Rs *r = bsearch(&key, rs, nrs, sizeof *rs, cmprs);
    return r ? (int)(r - rs) : -1;
}
/* code part of a line: comments and string contents blanked; `block` carries a comment over lines */
static void code_of(const char *l, char *o, size_t cap, int *block) {
    size_t k = 0; int str = 0;
    for (const char *p = l; *p && k + 1 < cap; p++) {
        if (*block) { if (p[0] == '*' && p[1] == '/') { *block = 0; p++; } continue; }
        if (str) { if (*p == '\\' && p[1]) p++; else if (*p == '"') { str = 0; o[k++] = '"'; } continue; }
        if (p[0] == '/' && p[1] == '/') break;
        if (p[0] == '/' && p[1] == '*') { *block = 1; p++; continue; }
        if (*p == '"') { str = 1; o[k++] = '"'; continue; }
        if (p[0] == '\'' && p[1] == '"' && p[2] == '\'') { p += 2; continue; }
        o[k++] = *p;
    }
    o[k] = 0;
}
static void load_rs(void) {
    walk("crates");
    qsort(rs, nrs, sizeof *rs, cmprs);
    for (int i = 0; i < nrs; i++) {
        char p[1024]; snprintf(p, sizeof p, "%s/%s", repo, rs[i].path);
        char *b = slurp(p);
        if (!b) continue;
        rs[i].nl = split_lines(b, &rs[i].l);
        rs[i].lines = rs[i].nl;
        rs[i].test_from = rs[i].nl;
        int block = 0; char c[8192];
        for (int j = 0; j < rs[i].nl; j++) {
            code_of(rs[i].l[j], c, sizeof c, &block);
            char *t = c; while (*t == ' ' || *t == '\t') t++;
            if (!strncmp(t, "#[cfg(test)]", 12) && rs[i].test_from == rs[i].nl) {
                for (int q = j; q < rs[i].nl && q < j + 4; q++) {
                    const char *u = strstr(rs[i].l[q], "mod ");
                    if (u && !strchr(u, ';')) { rs[i].test_from = j; break; }
                }
            }
            if (*t && *t != '#') rs[i].code++;
        }
    }
}

/* ---------- names ---------- */
#define MN 14
typedef struct {
    char raw[96], n[96];
    int weak, own_only;
    int own_def, own_use, oth_def, oth_use;
    int def_file, def_line, use_file, use_line, named_file_def_line;
} Name;
typedef struct {
    char id[12], set[8], crate[40], file[300], orig[300], waits[300], under[600];
    char *text;
    int line, line_now, gone;
    char named[300]; int named_lines, named_fi, named_amb;
    Name nm[MN]; int nn, subj;      /* subj: the lane's table gave the names */
    int by_file, noclaim;
    char tool[12], rule[12];
    char verdict[12], basis[6], place[320], saw[700];
    int imports; char lane[8]; int in_test;
} Row;
static Row rows[400]; static int nrows;

static const char *STOP[] = { "typescript", "javascript", "zcodium", "zcode", "powershell", "windows", "macos", "oauth",
    "bigmodel", "websocket", "nodejs", "github", "none", "some", "true", "false", "null", "undefined", "string", "option",
    "vec", "result", "promise", "async", "await", "self", "the", "rust", "json", "node", "posix", "zhipu", "porting",
    "std", "new", "options", "linux", "win32", "darwin", "btreemap", "hashmap", "arc", "box", "type", "const", 0 };
static int stopped(const char *n) { for (int i = 0; STOP[i]; i++) if (!strcmp(STOP[i], n)) return 1; return 0; }

static void add_name(Row *r, const char *s, int len, int weak) {
    if (len < 3 || len > 90 || r->nn == MN) return;
    char raw[96]; snprintf(raw, sizeof raw, "%.*s", len, s);
    if (isdigit((unsigned char)raw[0]) || !strncmp(raw, "zc_", 3)) return;
    char n[96]; norm(raw, n, sizeof n);
    if (strlen(n) < 3 || stopped(n)) return;
    for (int i = 0; i < r->nn; i++) if (!strcmp(r->nm[i].n, n)) { if (!weak) r->nm[i].weak = 0; return; }
    Name *x = &r->nm[r->nn++]; memset(x, 0, sizeof *x);
    strcpy(x->raw, raw); strcpy(x->n, n); x->weak = weak; x->def_file = x->use_file = -1;
}
static int strong(const char *s, int len) {
    int lower = 0, hump = 0, under = 0;
    for (int i = 0; i < len; i++) {
        if (s[i] == '_') under = 1;
        if (islower((unsigned char)s[i])) lower = 1;
        if (i && isupper((unsigned char)s[i]) && islower((unsigned char)s[i - 1])) hump = 1;
    }
    return hump || (under && len > 3) || (under && !lower);
}
static int file_ext(const char *s, int len) {
    static const char *E[] = { ".ts", ".tsx", ".js", ".mjs", ".cjs", ".rs", ".md", ".json", ".toml", ".sh", ".txt", ".tsv", 0 };
    for (int i = 0; E[i]; i++) { int m = strlen(E[i]); if (len > m && !strncmp(s + len - m, E[i], m)) return 1; }
    return 0;
}
static void take_names(Row *r, const char *t) {
    int tick = 0;
    for (const char *p = t; *p;) {
        if (*p == '`') { tick ^= 1; p++; continue; }
        /* a token: word characters and . - / */
        if (!(wordc((unsigned char)*p) || *p == '/' || *p == '.' || *p == '-')) { p++; continue; }
        const char *e = p; while (wordc((unsigned char)*e) || *e == '/' || *e == '.' || *e == '-') e++;
        int len = e - p; while (len && (p[len - 1] == '.' || p[len - 1] == '-')) len--;
        if (!file_ext(p, len)) {
            for (const char *q = p; q < p + len;) {
                if (!wordc((unsigned char)*q)) { q++; continue; }
                const char *s = q; while (q < p + len && wordc((unsigned char)*q)) q++;
                int m = q - s;
                if (s + m >= t + strlen(t) && strlen(t) >= 399) ;   /* cut by the register at 400 */
                else if (strong(s, m)) add_name(r, s, m, 0);
                else if (tick) add_name(r, s, m, 1);
            }
        }
        p = e;
    }
}

/* ---------- ledger ---------- */
typedef struct { char *ts, *rust; int imports; } Led;
static Led led[4000]; static int nled;
static void load_ledger(void) {
    char p[1024]; snprintf(p, sizeof p, "%s/ledger/port.tsv", repo);
    char **l; int n = split_lines(need(p), &l);
    for (int i = 1; i < n && nled < 4000; i++) {
        char *c[13];
        if (split_tabs(l[i], c, 13) != 13) die("ledger row without 13 columns: ", c[0]);
        led[nled].ts = c[11]; led[nled].rust = c[12]; nled++;
    }
}
static int suffix(const char *path, const char *s) {
    size_t a = strlen(path), b = strlen(s);
    return b <= a && !strcmp(path + a - b, s) && (a == b || path[a - b - 1] == '/');
}
/* importers: for every original of a ledger row, the relative specifiers of its `from` and `import(` */
static void load_imports(const char *root) {
    for (int i = 0; i < nled; i++) {
        char p[2048]; snprintf(p, sizeof p, "%s/%s", root, led[i].ts);
        char *b = slurp(p);
        if (!b) continue;
        for (char *h = b; (h = strpbrk(h, "\"'")); h++) {
            if (h[1] != '.' || (h[2] != '/' && h[2] != '.') || h - b < 5) continue;
            if (strncmp(h - 5, "from ", 5) && strncmp(h - 7 < b ? b : h - 7, "import(", 7)) continue;
        char path[1024]; snprintf(path, sizeof path, "%s", led[i].ts);
        char *s = strrchr(path, '/'); if (s) *s = 0; else path[0] = 0;
        char spec[512]; snprintf(spec, sizeof spec, "%.*s", (int)strcspn(h + 1, "\"'\n"), h + 1);
        for (char *q = strtok(spec, "/"); q; q = strtok(0, "/")) {
            if (!strcmp(q, ".")) continue;
            if (!strcmp(q, "..")) { s = strrchr(path, '/'); if (s) *s = 0; else path[0] = 0; continue; }
            if (strlen(path) + strlen(q) + 2 < sizeof path) { if (path[0]) strcat(path, "/"); strcat(path, q); }
        }
        char base[1024]; snprintf(base, sizeof base, "%s", path);
        char *dot = strrchr(base, '.'), *sl = strrchr(base, '/');
        if (dot && (!sl || dot > sl) && (!strcmp(dot, ".js") || !strcmp(dot, ".jsx") || !strcmp(dot, ".mjs") || !strcmp(dot, ".ts") || !strcmp(dot, ".tsx"))) *dot = 0;
        static const char *T[] = { ".ts", ".tsx", "/index.ts", "/index.tsx", 0 };
        for (int k = 0, hit = 0; T[k] && !hit; k++) {
            char w[1100]; snprintf(w, sizeof w, "%s%s", base, T[k]);
            for (int j = 0; j < nled; j++) if (!strcmp(led[j].ts, w)) { led[j].imports++; hit = 1; break; }
        }
        }
        free(b);
    }
}

/* ---------- rows ---------- */
static void load_register(const char *lane) {
    char p[1024]; snprintf(p, sizeof p, "%s/OPEN-REGISTER.tsv", lane);
    char **l; int n = split_lines(need(p), &l);
    for (int i = 1; i < n; i++) {
        char *c[11]; split_tabs(l[i], c, 11);
        if (strcmp(c[8], "WAITS_ON_FILE") && strcmp(c[8], "NOT_PORTED")) continue;
        Row *r = &rows[nrows++];
        snprintf(r->id, sizeof r->id, "R%d", i + 1); strcpy(r->set, c[8]);
        snprintf(r->crate, sizeof r->crate, "%s", c[0]); snprintf(r->file, sizeof r->file, "%s", c[1]);
        snprintf(r->orig, sizeof r->orig, "%s", c[3]); r->line = atoi(c[4]); r->text = c[5];
        snprintf(r->under, sizeof r->under, "%s", c[7]); snprintf(r->waits, sizeof r->waits, "%s", c[10]);
    }
}
static void load_body(const char *lane) {
    char p[1024]; snprintf(p, sizeof p, "%s/OPEN-BODY.tsv", lane);
    char **l; int n = split_lines(need(p), &l);
    for (int i = 1; i < n; i++) {
        char *c[8]; split_tabs(l[i], c, 8);
        if (!strstr(c[5], "not ported") && !strstr(c[5], "waits on")) continue;
        Row *r = &rows[nrows++];
        snprintf(r->id, sizeof r->id, "B%d", i + 1); strcpy(r->set, "BODY");
        snprintf(r->crate, sizeof r->crate, "%s", c[0]); snprintf(r->file, sizeof r->file, "%s", c[1]);
        r->line = atoi(c[2]); r->text = c[4];
        for (int j = 0; j < nled; j++) if (!strcmp(led[j].rust, r->file)) { snprintf(r->orig, sizeof r->orig, "%s", led[j].ts); break; }
    }
}
/* append text without comment marks, single blanks, "::" as "/" */
static void flat_add(char *o, int *k, int cap, int *ln, const char *s, int line) {
    while (*s == ' ' || *s == '\t') s++;
    if (!strncmp(s, "//", 2)) { s += 2; while (*s == '/' || *s == '!') s++; }
    for (; *s && *k + 2 < cap; s++) {
        char c = *s == '\t' ? ' ' : *s;
        if (c == ':' && s[1] == ':') { c = '/'; s++; }
        if (c == ' ' && *k && o[*k - 1] == ' ') continue;
        ln[*k] = line; o[(*k)++] = c;
    }
    if (*k && o[*k - 1] != ' ' && *k + 1 < cap) { ln[*k] = line; o[(*k)++] = ' '; }
    o[*k] = 0;
}
static void locate(Row *r) {
    int fi = find_rs(r->file);
    r->gone = 1; r->line_now = r->line;
    if (fi < 0) return;
    static char flat[1 << 21]; static int ln[1 << 21]; int k = 0; flat[0] = 0;
    for (int i = 0; i < rs[fi].nl; i++) flat_add(flat, &k, 1 << 21, ln, rs[fi].l[i], i + 1);
    char key[2048]; int m = 0;
    const char *t = r->text;
    while (*t == ' ' || *t == '/' || *t == '!') t++;
    while (*t == '-' || *t == '*' || *t == '#') t++;
    while (*t == ' ') t++;
    for (; *t && m < 36; t++) {
        if ((*t == '\\' && t[1] == 'u') || (unsigned char)*t > 126) break;
        if (*t == ' ' && m && key[m - 1] == ' ') continue;
        key[m++] = *t;
    }
    while (m && key[m - 1] == ' ') m--;
    key[m] = 0;
    int best = 0, bd = 1 << 30;
    for (char *h = m ? strstr(flat, key) : 0; h; h = strstr(h + 1, key)) {
        int d = abs(ln[h - flat] - r->line);
        if (d < bd) { bd = d; best = ln[h - flat]; }
    }
    if (best) { r->gone = 0; r->line_now = best; }
    if (!strcmp(r->set, "BODY")) r->in_test = r->line_now - 1 >= rs[fi].test_from || strstr(r->file, "/tests/") != 0;
}
static void named_file(Row *r) {
    r->named_fi = -1; r->named_lines = -1;
    const char *srcs[2] = { r->waits, r->text };
    for (int s = 0; s < 2 && !r->named[0]; s++) {
        for (const char *p = srcs[s]; *p && !r->named[0];) {
            if (!(wordc((unsigned char)*p) || *p == '/' || *p == '.' || *p == '-')) { p++; continue; }
            const char *e = p; while (wordc((unsigned char)*e) || *e == '/' || *e == '.' || *e == '-') e++;
            int len = e - p; while (len && p[len - 1] == '.') len--;
            char t[300]; snprintf(t, sizeof t, "%.*s", len < 299 ? len : 299, p);
            p = e;
            char *d = strrchr(t, '.');
            if (!d || (strcmp(d, ".ts") && strcmp(d, ".tsx") && strcmp(d, ".js") && strcmp(d, ".mjs") && strcmp(d, ".rs"))) continue;
            char *q = t; while (!strncmp(q, "./", 2) || !strncmp(q, "../", 3)) q = strchr(q, '/') + 1;
            if (strstr(q, "lanes/") || (r->orig[0] && suffix(r->orig, q)) || suffix(r->file, q)) continue;
            int hit = -1, cnt = 0, near = -1, ncnt = 0;
            char dir[300]; snprintf(dir, sizeof dir, "%s", r->orig); char *sl = strrchr(dir, '/'); if (sl) sl[1] = 0;
            char alt[320]; snprintf(alt, sizeof alt, "%s", q);
            char *ad = strrchr(alt, '.'); if (ad && !strcmp(ad, ".js")) strcpy(ad, ".ts");
            for (int j = 0; j < nled; j++) {
                if (!suffix(led[j].ts, alt) && !suffix(led[j].rust, q)) continue;
                if (hit >= 0 && !strcmp(led[hit].rust, led[j].rust)) continue;
                hit = j; cnt++;
                if (dir[0] && !strncmp(led[j].ts, dir, strlen(dir))) { near = j; ncnt++; }
            }
            if (cnt == 0) continue;
            int use = cnt == 1 ? hit : ncnt == 1 ? near : -1;
            snprintf(r->named, sizeof r->named, "%s", use < 0 ? q : led[use].rust);
            if (use < 0) { r->named_amb = 1; continue; }
            r->named_fi = find_rs(led[use].rust);
            r->named_lines = r->named_fi < 0 ? 0 : rs[r->named_fi].lines;
        }
    }
}

/* ---------- subjects ---------- */
static void load_subjects(const char *lane) {
    char p[1024]; snprintf(p, sizeof p, "%s/truth-subjects.tsv", lane);
    char *b = slurp(p);
    if (!b) return;
    char **l; int n = split_lines(b, &l);
    for (int i = 0; i < n; i++) {
        char *c[2]; split_tabs(l[i], c, 2);
        int k = 0; while (k < nrows && strcmp(rows[k].id, c[0])) k++;
        if (k == nrows) die("subject for an unknown row ", c[0]);
        Row *r = &rows[k]; r->nn = 0; r->subj = 1;
        for (char *q = strtok(c[1], " "); q; q = strtok(0, " ")) {
            if (!strcmp(q, "-")) continue;
            if (!strcmp(q, "=file")) { if (!r->named[0] || r->named_amb) die("=file without a named file: ", r->id); r->by_file = 1; continue; }
            if (!strcmp(q, "!noclaim")) { r->noclaim = 1; continue; }
            char *at = strchr(q, '@'); if (at) *at = 0;
            int before = r->nn;
            add_name(r, q, strlen(q), 0);
            if (r->nn == before) die("subject name not taken (stoplist, short or twice): ", q);
            if (at) r->nm[r->nn - 1].own_only = 1;
        }
    }
}

static int defword(const char *w) {
    static const char *D[] = { "fn", "struct", "enum", "const", "static", "mod", "type", "trait", "macro_rules", 0 };
    for (int i = 0; D[i]; i++) if (!strcmp(D[i], w)) return 1;
    return 0;
}
static void search(void) {
    for (int f = 0; f < nrs; f++) {
        if (strstr(rs[f].path, "/tests/")) continue;
        int block = 0; char c[8192];
        for (int j = 0; j < rs[f].test_from; j++) {
            code_of(rs[f].l[j], c, sizeof c, &block);
            char prev[96] = ""; int ntok = 0;
            for (const char *p = c; *p;) {
                if (!wordc((unsigned char)*p)) { p++; continue; }
                const char *s = p; while (wordc((unsigned char)*p)) p++;
                char id[96], n[96]; snprintf(id, sizeof id, "%.*s", (int)(p - s), s); norm(id, n, sizeof n);
                if (!strcmp(id, "pub") || !strcmp(id, "crate")) continue;
                int def = defword(prev);
                if (!ntok) {
                    const char *a = p; while (*a == ' ') a++;
                    int upper = isupper((unsigned char)id[0]);
                    if ((*a == ':' && a[1] != ':') || (upper && (*a == ',' || *a == '{' || *a == '(') && !strchr(c, '=') && !strchr(c, ';') && !strchr(c, '.'))) def = 1;
                }
                ntok++;
                strcpy(prev, id);
                for (int k = 0; k < nrows; k++) for (int q = 0; q < rows[k].nn; q++) {
                    Name *x = &rows[k].nm[q];
                    if (x->n[0] != n[0] || strcmp(x->n, n)) continue;
                    int own = !strcmp(rs[f].path, rows[k].file);
                    if (def) {
                        if (own) x->own_def++; else x->oth_def++;
                        if (x->def_file < 0) { x->def_file = f; x->def_line = j + 1; }
                        if (f == rows[k].named_fi && !x->named_file_def_line) x->named_file_def_line = j + 1;
                    } else {
                        if (own) x->own_use++; else x->oth_use++;
                        if (x->use_file < 0) { x->use_file = f; x->use_line = j + 1; }
                    }
                }
            }
        }
    }
}

static void decide(Row *r) {
    int fi = find_rs(r->file);
    int n = 0, defd = 0, none = 0;
    for (int q = 0; q < r->nn; q++) {
        Name *x = &r->nm[q];
        if (x->weak) continue;
        n++;
        if (x->own_only) {
            if (!(x->own_def + x->own_use)) none++;
        } else if (x->own_def + x->oth_def) defd++;
        else if (!(x->own_use + x->oth_use)) none++;
    }
    const char *v = "NO_NAME", *rule = "-";
    if (r->gone) { v = "GONE"; rule = "gone"; }
    else if (r->noclaim) { v = "NO_CLAIM"; rule = "lane-text"; }
    else if (r->by_file && r->named_lines > 1) { v = "STALE"; rule = "file-ported"; snprintf(r->place, sizeof r->place, "%s:1 (%d lines)", r->named, r->named_lines); }
    else if (r->named_lines == 1 ||(r->named[0] && !r->named_amb && r->named_lines == 0)) { v = "STILL_TRUE"; rule = "file"; snprintf(r->place, sizeof r->place, "%s (%d lines)", r->named, r->named_lines); }
    else if (!n && !r->subj && fi >= 0 && rs[fi].code == 0) { v = "STILL_TRUE"; rule = "own-empty"; snprintf(r->place, sizeof r->place, "%s holds no code line", r->file); }
    else if (n && none == n) {
        v = "STILL_TRUE"; rule = "nowhere";
        for (int q = 0; q < r->nn; q++) if (r->nm[q].own_only) {
            Name *x = &r->nm[q]; rule = "own-absent";
            if (x->def_file >= 0) { snprintf(r->place, sizeof r->place, "not in this file; defined at %s:%d (%s)", rs[x->def_file].path, x->def_line, x->raw); break; }
        }
    }
    else if (n && defd == n) {
        v = "STALE"; rule = "defined";
        for (int q = 0; q < r->nn; q++) {
            Name *x = &r->nm[q];
            if (x->weak) continue;
            if (x->named_file_def_line) snprintf(r->place, sizeof r->place, "%s:%d (%s)", rs[r->named_fi].path, x->named_file_def_line, x->raw);
            else snprintf(r->place, sizeof r->place, "%s:%d (%s)", rs[x->def_file].path, x->def_line, x->raw);
            break;
        }
    } else if (n || (r->named[0] && r->named_lines > 1)) v = "PARTLY";
    strcpy(r->tool, v); strcpy(r->rule, rule); strcpy(r->verdict, v);
    strcpy(r->basis, "tool");
}
static void load_verdicts(const char *lane) {
    char p[1024]; snprintf(p, sizeof p, "%s/truth-verdicts.tsv", lane);
    char *b = slurp(p);
    if (!b) return;
    char **l; int n = split_lines(b, &l);
    for (int i = 0; i < n; i++) {
        char *c[4]; split_tabs(l[i], c, 4);
        int k = 0; while (k < nrows && strcmp(rows[k].id, c[0])) k++;
        if (k == nrows) die("verdict for an unknown row ", c[0]);
        if (strcmp(c[1], "STALE") && strcmp(c[1], "STILL_TRUE") && strcmp(c[1], "UNSETTLED") && strcmp(c[1], "PARTLY") && strcmp(c[1], "NO_CLAIM")) die("unknown verdict of row ", c[0]);
        if ((!strcmp(c[1], "STALE") || !strcmp(c[1], "PARTLY")) && !strchr(c[2], ':')) die("STALE or PARTLY without file and line: ", c[0]);
        Row *r = &rows[k];
        snprintf(r->verdict, sizeof r->verdict, "%s", c[1]); strcpy(r->basis, "read");
        snprintf(r->place, sizeof r->place, "%s", c[2]); snprintf(r->saw, sizeof r->saw, "%s", c[3]);
    }
}
static void lane_of(Row *r, const char *dir) {
    static char *list[3]; static const char *N[] = { "t26", "t23", "t18" };
    strcpy(r->lane, "none");
    for (int i = 0; i < 3; i++) {
        if (!list[i]) { char p[1024]; snprintf(p, sizeof p, "%s/%s.files", dir, N[i]); list[i] = need(p); }
        size_t m = strlen(r->file);
        for (char *h = strstr(list[i], r->file); h; h = strstr(h + 1, r->file))
            if ((h == list[i] || h[-1] == '\n') && (h[m] == '\n' || !h[m])) { strcpy(r->lane, N[i]); return; }
    }
}
/* ASCII out, "::" as "/", at most max characters */
static void put(FILE *o, const char *s, int max) {
    int k = 0;
    while (*s && k < max) {
        unsigned char c = *s;
        if (c == ':' && s[1] == ':') { fputc('/', o); s += 2; k++; continue; }
        if (c < 127) { fputc(c == '\t' || c == '\n' ? ' ' : c, o); s++; k++; continue; }
        int extra = c >= 0xF0 ? 3 : c >= 0xE0 ? 2 : c >= 0xC0 ? 1 : 0;
        unsigned u = extra == 3 ? c & 7 : extra == 2 ? c & 15 : c & 31;
        s++;
        for (int i = 0; i < extra && (*s & 0xC0) == 0x80; i++) u = u << 6 | (*s++ & 63);
        k += fprintf(o, "\\u{%X}", u);
    }
}
static int cmprow(const void *a, const void *b) {
    const Row *x = a, *y = b;
    if (x->imports != y->imports) return y->imports - x->imports;
    int c = strcmp(x->file, y->file);
    return c ? c : x->line - y->line;
}

int main(int argc, char **argv) {
    if (argc != 6) { fprintf(stderr, "usage: truth REPO LANE_DIR LANE_LIST_DIR COMMIT ORIGINAL_ROOT\n"); return 2; }
    repo = argv[1];
    load_ledger(); load_imports(argv[5]); load_rs();
    load_register(argv[2]); load_body(argv[2]);
    for (int k = 0; k < nrows; k++) {
        Row *r = &rows[k];
        for (int j = 0; j < nled; j++) if (!strcmp(led[j].rust, r->file)) r->imports += led[j].imports;
        locate(r); named_file(r); take_names(r, r->text); lane_of(r, argv[3]);
    }
    load_subjects(argv[2]);
    search();
    for (int k = 0; k < nrows; k++) decide(&rows[k]);
    load_verdicts(argv[2]);
    for (int k = 0; k < nrows; k++) if (rows[k].basis[0] == 't' && (!strcmp(rows[k].verdict, "PARTLY") || !strcmp(rows[k].verdict, "NO_NAME"))) strcpy(rows[k].verdict, "OPEN");
    qsort(rows, nrows, sizeof rows[0], cmprow);
    char p[1024]; snprintf(p, sizeof p, "%s/OPEN-TRUTH.tsv", argv[2]);
    FILE *o = fopen(p, "w"); if (!o) die("cannot write ", p);
    fprintf(o, "id\tset\tcrate\trust_file\tline\tline_now\tsentence\tnamed_file\tnamed_lines\tnames\ttool_verdict\ttool_rule\tverdict\tbasis\tplace\tsaw\timporters\tlane\tin_test\tnames_by\n");
    for (int k = 0; k < nrows; k++) {
        Row *r = &rows[k];
        fprintf(o, "%s\t%s\t%s\t%s\t%d\t%d\t", r->id, r->set, r->crate, r->file, r->line, r->line_now);
        put(o, r->text, 400);
        fprintf(o, "\t"); put(o, r->named[0] ? r->named : "-", 200); fprintf(o, "\t%d\t", r->named_lines);
        for (int q = 0; q < r->nn; q++) {
            Name *x = &r->nm[q];
            fprintf(o, "%s%s%s=d%d/u%d,own:d%d/u%d", q ? " " : "", x->raw, x->weak ? "(weak)" : "", x->oth_def, x->oth_use, x->own_def, x->own_use);
        }
        fprintf(o, "\t%s\t%s\t%s\t%s\t", r->tool, r->rule, r->verdict, r->basis);
        put(o, r->place[0] ? r->place : "-", 300); fprintf(o, "\t"); put(o, r->saw[0] ? r->saw : "-", 600);
        fprintf(o, "\t%d\t%s\t%s\t%s\n", r->imports, r->lane, strcmp(r->set, "BODY") ? "-" : r->in_test ? "test" : "program", r->subj ? "lane" : "rule");
    }
    fclose(o);
    snprintf(p, sizeof p, "%s/truth-review.txt", argv[2]);
    o = fopen(p, "w"); if (!o) die("cannot write ", p);
    for (int k = 0; k < nrows; k++) {
        Row *r = &rows[k];
        fprintf(o, "%s %s/%s %s:%d imp%d | ", r->id, r->verdict, r->rule, r->file + 7, r->line_now, r->imports);
        put(o, r->text, 260);
        if (r->named[0]) fprintf(o, " | F=%s(%d)", r->named + (strncmp(r->named, "crates/", 7) ? 0 : 7), r->named_lines);
        for (int q = 0; q < r->nn; q++) {
            Name *x = &r->nm[q];
            fprintf(o, " | %s%s d%d u%d", x->raw, x->weak ? "?" : "", x->oth_def + x->own_def, x->oth_use + x->own_use);
            if (x->def_file >= 0) fprintf(o, " %s:%d", rs[x->def_file].path + 7, x->def_line);
        }
        fputc('\n', o);
    }
    fclose(o);
    static const char *V[] = { "STILL_TRUE", "STALE", "PARTLY", "NO_CLAIM", "UNSETTLED", "OPEN", "GONE" };
    int nread = 0;
    printf("commit %s: rs files %d, rows %d:", argv[4], nrs, nrows);
    for (int i = 0; i < 7; i++) {
        int v = 0;
        for (int k = 0; k < nrows; k++) v += !strcmp(rows[k].verdict, V[i]);
        printf(" %s %d", V[i], v);
    }
    for (int k = 0; k < nrows; k++) nread += rows[k].basis[0] == 'r';
    printf(", by read %d\n", nread);
    return 0;
}
