/* Run 6, deliverable 2: candidates for the port's stand-in of every name the
 * services take from an outside module, and the merged table.
 *   tcc -Wall -Werror -run standins.c ROOT REPO LANE_DIR
 * Reads  REPO/ledger/port.tsv, REPO/lanes/t24/replacement-needs.tsv,
 *        LANE_DIR/standin-hints.tsv (key, ERE that a candidate Rust line matches),
 *        LANE_DIR/standin-judged.tsv if present (the lane's verdicts).
 * PORTED original: a ledger row whose Rust file has more than one line.
 * CALL SITE: the file imports the name from the module (with or without `node:`)
 * and writes `name(`, or imports the module whole and writes `alias.name(`; for
 * a name with no call, the word itself (a type or a constant).
 * PAIR: strength 3, the Rust file of the port has a fn named as the snake case
 * of the original's enclosing function and a hint line stands in that fn;
 * strength 1, a hint line stands elsewhere in the port's file.
 * DOC: a doc line of the port that writes `module.name`, or the name in
 * backticks together with `node` on the line.
 * Writes standin-cands.tsv, standin-files.tsv (the Rust files that cover the
 * most names with a strength 3 pair), and, with the judged table, stand-ins.tsv. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include <dirent.h>
#include <regex.h>
#include <sys/stat.h>

#define GROW(a, n, c) do { if ((n) == (c)) { (c) = (c) ? (c) * 2 : 64; (a) = realloc((a), (size_t)(c) * sizeof *(a)); if (!(a)) exit(2); } } while (0)
typedef struct { char *path; char *text; char **l; int n, cl; } Src;
typedef struct { char mod[32], used[80], verdict[24]; int files, calls; char ere[200]; regex_t re; int callers, ported, p3, p1, docs; } Nm;
static Nm nm[200]; static int nnm;
static Src *ts, *rs; static int nts, cts, nrs, crs;
typedef struct { int ts, rs, crate_ok; char rust[256], crate[40]; } Row;
static Row *row; static int nrow, crow;
typedef struct { int n, strength, sites, oline, rline; const char *tsp, *rsp; char otext[120], rtext[120]; } Pair;
static Pair *pr; static int npr, cpr;

static int load(Src *s, const char *root, const char *rel) {
    char p[1024];
    snprintf(p, sizeof p, "%s/%s", root, rel);
    FILE *f = fopen(p, "rb");
    if (!f) return 0;
    fseek(f, 0, SEEK_END);
    long len = ftell(f);
    rewind(f);
    memset(s, 0, sizeof *s);
    s->text = malloc((size_t)len + 1);
    if (fread(s->text, 1, (size_t)len, f) != (size_t)len) exit(2);
    s->text[len] = 0;
    fclose(f);
    s->path = strdup(rel);
    for (char *c = s->text; c && *c;) {
        GROW(s->l, s->n, s->cl);
        s->l[s->n++] = c;
        char *e = strchr(c, '\n');
        if (e) *e++ = 0;
        c = e;
    }
    return 1;
}
static int split(char *line, char **f, int max) {
    int n = 0;
    line[strcspn(line, "\n")] = 0;
    for (char *s = line; s && n < max;) { f[n++] = s; s = strchr(s, '\t'); if (s) *s++ = 0; }
    return n;
}
static int idc(char c) { return isalnum((unsigned char)c) || c == '_' || c == '$'; }
static const char *word(const char *l, const char *w) {
    size_t n = strlen(w);
    for (const char *s = l; (s = strstr(s, w)); s++)
        if ((s == l || (!idc(s[-1]) && s[-1] != '.')) && !idc(s[n])) return s;
    return NULL;
}
static void clip(char *d, size_t cap, const char *s) {
    while (*s == ' ') s++;
    size_t i = 0;
    for (; s[i] && i < cap - 1; i++) d[i] = (unsigned char)s[i] < 32 || (unsigned char)s[i] > 126 ? ' ' : s[i];
    d[i] = 0;
}
/* how file s binds `name` of module mod: the text a call site writes */
static int binding(const Src *s, const char *mod, const char *name, char *out, size_t cap) {
    char q1[64], q2[64];
    const char *bare = !strncmp(mod, "node:", 5) ? mod + 5 : mod;
    char head[80];
    snprintf(head, sizeof head, "%s", name);
    char *dot = strchr(head, '.');
    if (dot) *dot = 0;
    for (int i = 0; i < s->n; i++) {
        const char *l = s->l[i];
        if (!strstr(l, "from ")) continue;
        int hit = 0;
        for (int k = 0; k < 2 && !hit; k++) {
            snprintf(q1, sizeof q1, "\"%s\"", k ? bare : mod);
            snprintf(q2, sizeof q2, "'%s'", k ? bare : mod);
            hit = strstr(l, q1) || strstr(l, q2);
        }
        if (!hit) continue;
        int j = i;
        while (j > 0 && strncmp(s->l[j], "import", 6) && strncmp(s->l[j], "export", 6)) j--;
        static char stmt[8192];
        size_t u = 0;
        stmt[0] = 0;
        for (int k = j; k <= i && u + 200 < sizeof stmt; k++) u += (size_t)snprintf(stmt + u, sizeof stmt - u, "%.190s ", s->l[k]);
        const char *br = strchr(stmt, '{'), *end = br ? strchr(br, '}') : NULL;
        if (br && end) {
            const char *w = word(br, head);
            if (w && w < end) {
                const char *a = w + strlen(head);
                while (*a == ' ') a++;
                char alias[80] = "";
                if (!strncmp(a, "as ", 3)) sscanf(a + 3, "%79[A-Za-z0-9_$]", alias);
                snprintf(out, cap, "%s%s%s", *alias ? alias : head, dot ? "." : "", dot ? strchr(name, '.') + 1 : "");
                return 1;
            }
        }
        /* import x from, import * as x from */
        char alias[80] = "";
        const char *a = strstr(stmt, "* as ");
        if (a) sscanf(a + 5, "%79[A-Za-z0-9_$]", alias);
        else if (!strncmp(stmt, "import ", 7) && stmt[7] != '{' && strncmp(stmt + 7, "type ", 5)) sscanf(stmt + 7, "%79[A-Za-z0-9_$]", alias);
        if (*alias) {
            const char *rest = name;
            if (!strncmp(name, alias, strlen(alias)) && name[strlen(alias)] == '.') rest = name + strlen(alias) + 1;
            snprintf(out, cap, "%s.%s", alias, rest);
            return 1;
        }
    }
    return 0;
}
/* name of the function around line i of a TypeScript file */
static void enclosing(const Src *s, int i, char *out, size_t cap) {
    static regex_t re;
    static int made;
    if (!made) {
        regcomp(&re, "^[ \t]*(export )?(default )?(async )?function[ *]+([A-Za-z0-9_$]+)|^[ \t]*(export )?(const|let) ([A-Za-z0-9_$]+) *=[^;]*(=>|function)|^[ \t]*((private|public|protected|static|override) )*(async )?([A-Za-z0-9_$]+)(<[^>]*>)?\\([^;]*$", REG_EXTENDED);
        made = 1;
    }
    out[0] = 0;
    for (; i >= 0; i--) {
        regmatch_t m[14];
        if (regexec(&re, s->l[i], 14, m, 0)) continue;
        int g = m[4].rm_so >= 0 ? 4 : m[7].rm_so >= 0 ? 7 : 12;
        if (m[g].rm_so < 0) continue;
        snprintf(out, cap, "%.*s", (int)(m[g].rm_eo - m[g].rm_so), s->l[i] + m[g].rm_so);
        if (!strcmp(out, "if") || !strcmp(out, "for") || !strcmp(out, "while") || !strcmp(out, "switch") || !strcmp(out, "catch")) { out[0] = 0; continue; }
        return;
    }
}
static void snake(const char *in, char *out, size_t cap) {
    size_t o = 0;
    for (size_t i = 0; in[i] && o + 2 < cap; i++) {
        if (isupper((unsigned char)in[i])) {
            if (i && (islower((unsigned char)in[i - 1]) || isdigit((unsigned char)in[i - 1]) || (in[i + 1] && islower((unsigned char)in[i + 1])))) out[o++] = '_';
            out[o++] = (char)tolower((unsigned char)in[i]);
        } else out[o++] = in[i];
    }
    out[o] = 0;
}
static int comment(const char *l) { while (*l == ' ') l++; return !strncmp(l, "//", 2) || !strncmp(l, "use ", 4); }
/* first hint line inside fn `f`; else first hint line before the tests */
static int rust_line(const Src *r, const regex_t *re, const char *f, int *strength) {
    char a[140], b[140];
    snprintf(a, sizeof a, "fn %s(", f);
    snprintf(b, sizeof b, "fn %s<", f);
    if (*f) for (int i = 0; i < r->n; i++) {
        if (!strstr(r->l[i], a) && !strstr(r->l[i], b)) continue;
        int depth = 0, open = 0;
        for (int k = i; k < r->n; k++) {
            if (!comment(r->l[k]) && !regexec(re, r->l[k], 0, NULL, 0) && k > i) { *strength = 3; return k; }
            for (const char *c = r->l[k]; *c; c++) { if (*c == '{') { depth++; open = 1; } else if (*c == '}') depth--; }
            if (open && depth <= 0) break;
        }
    }
    for (int i = 0; i < r->n; i++) {
        if (strstr(r->l[i], "#[cfg(test)]")) break;
        if (!comment(r->l[i]) && !regexec(re, r->l[i], 0, NULL, 0)) { *strength = 1; return i; }
    }
    return -1;
}
static int by_pair(const void *a, const void *b) {
    const Pair *x = a, *y = b;
    if (x->n != y->n) return x->n - y->n;
    if (x->strength != y->strength) return y->strength - x->strength;
    if (x->sites != y->sites) return y->sites - x->sites;
    int c = strcmp(x->tsp, y->tsp);
    return c ? c : strcmp(x->rsp, y->rsp);
}
static int by_calls(const void *a, const void *b) {
    const Nm *x = a, *y = b;
    if (x->calls != y->calls) return y->calls - x->calls;
    if (x->files != y->files) return y->files - x->files;
    int c = strcmp(x->mod, y->mod);
    return c ? c : strcmp(x->used, y->used);
}
static char **rlist; static int nrl, crl;
static void walk(const char *repo, const char *rel) {
    char p[1024];
    snprintf(p, sizeof p, "%s/%s", repo, rel);
    DIR *d = opendir(p);
    if (!d) return;
    struct dirent *de;
    while ((de = readdir(d))) {
        if (de->d_name[0] == '.' || !strcmp(de->d_name, "target")) continue;
        char sub[1024], full[2100];
        snprintf(sub, sizeof sub, "%s/%s", rel, de->d_name);
        snprintf(full, sizeof full, "%s/%s", repo, sub);
        struct stat st;
        if (lstat(full, &st)) continue;
        if (S_ISDIR(st.st_mode)) walk(repo, sub);
        else if (strlen(sub) > 3 && !strcmp(sub + strlen(sub) - 3, ".rs")) { GROW(rlist, nrl, crl); rlist[nrl++] = strdup(sub); }
    }
    closedir(d);
}
static int cmps(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }
static FILE *out_open(const char *dir, const char *name) {
    char p[1024];
    snprintf(p, sizeof p, "%s/%s", dir, name);
    FILE *f = fopen(p, "w");
    if (!f) { perror(p); exit(2); }
    return f;
}

int main(int argc, char **argv) {
    if (argc != 4) { fprintf(stderr, "usage: ROOT REPO LANE_DIR\n"); return 2; }
    const char *root = argv[1], *repo = argv[2], *lane = argv[3];
    static char line[65536];
    char *f[64], p[1024];
    snprintf(p, sizeof p, "%s/lanes/t24/replacement-needs.tsv", repo);
    FILE *in = fopen(p, "r");
    if (!in) { perror(p); return 2; }
    for (int i = 0; fgets(line, sizeof line, in); i++) {
        if (!i || split(line, f, 8) < 6) continue;
        Nm *m = &nm[nnm++];
        snprintf(m->mod, sizeof m->mod, "%s", f[0]);
        snprintf(m->used, sizeof m->used, "%s", f[3]);
        m->files = atoi(f[4]);
        m->calls = atoi(f[5]);
    }
    fclose(in);
    qsort(nm, (size_t)nnm, sizeof *nm, by_calls);
    snprintf(p, sizeof p, "%s/standin-hints.tsv", lane);
    in = fopen(p, "r");
    if (!in) { perror(p); return 2; }
    for (int i = 0; fgets(line, sizeof line, in); i++) {
        if (!i || split(line, f, 2) < 2) continue;
        for (int k = 0; k < nnm; k++) {
            char key[128];
            snprintf(key, sizeof key, "%s|%s", nm[k].mod, nm[k].used);
            if (strlen(f[0]) == strlen(key) && !strcmp(key, f[0])) snprintf(nm[k].ere, sizeof nm[k].ere, "%s", f[1]);
        }
    }
    fclose(in);
    for (int k = 0; k < nnm; k++)
        if (!*nm[k].ere || regcomp(&nm[k].re, nm[k].ere, REG_EXTENDED | REG_NOSUB)) { printf("NO HINT %s|%s\n", nm[k].mod, nm[k].used); return 1; }

    snprintf(p, sizeof p, "%s/ledger/port.tsv", repo);
    in = fopen(p, "r");
    if (!in) { perror(p); return 2; }
    int ledger_ported = 0;
    for (int i = 0; fgets(line, sizeof line, in); i++) {
        if (!i || split(line, f, 16) < 13 || !*f[12]) continue;
        GROW(ts, nts, cts);
        GROW(rs, nrs, crs);
        if (!load(&rs[nrs], repo, f[12]) || rs[nrs].n < 2) continue;
        if (!load(&ts[nts], root, f[11])) { printf("NOT FOUND %s\n", f[11]); continue; }
        GROW(row, nrow, crow);
        row[nrow].ts = nts++;
        row[nrow].rs = nrs++;
        snprintf(row[nrow].crate, sizeof row[nrow].crate, "%s", f[3]);
        nrow++;
        ledger_ported++;
    }
    fclose(in);

    for (int k = 0; k < nnm; k++) for (int r = 0; r < nrow; r++) {
        const Src *t = &ts[row[r].ts], *u = &rs[row[r].rs];
        char how[200];
        if (!binding(t, nm[k].mod, nm[k].used, how, sizeof how)) continue;
        char call[210];
        snprintf(call, sizeof call, "%s(", how);
        int sites = 0, first = -1;
        for (int pass = 0; pass < 2 && !sites; pass++)
            for (int i = 0; i < t->n; i++) {
                if (strstr(t->l[i], " from ") || !strncmp(t->l[i], "import", 6)) continue;
                const char *w = word(t->l[i], how);
                if (!w) continue;
                if (!pass && w[strlen(how)] != '(' && w[strlen(how)] != '<') continue;
                sites++;
                if (first < 0) first = i;
            }
        if (!sites) continue;
        nm[k].callers++;
        /* the best of the call sites of this file */
        int best = 0, bo = first, bl = -1;
        for (int i = first; i < t->n && best < 3; i++) {
            if (!word(t->l[i], how) || !strncmp(t->l[i], "import", 6)) continue;
            char fn[120], sn[140];
            int st = 0;
            enclosing(t, i, fn, sizeof fn);
            snake(fn, sn, sizeof sn);
            int l = rust_line(u, &nm[k].re, sn, &st);
            if (l >= 0 && st > best) { best = st; bo = i; bl = l; }
        }
        if (bl < 0) continue;
        GROW(pr, npr, cpr);
        Pair *x = &pr[npr++];
        x->n = k; x->strength = best; x->sites = sites; x->oline = bo + 1; x->rline = bl + 1;
        x->tsp = t->path; x->rsp = u->path;
        clip(x->otext, 90, t->l[bo]);
        clip(x->rtext, 100, u->l[bl]);
        if (best == 3) nm[k].p3++; else nm[k].p1++;
    }
    qsort(pr, (size_t)npr, sizeof *pr, by_pair);

    FILE *c = out_open(lane, "standin-cands.tsv");
    fprintf(c, "n\tkey\tevidence\torig\toline\totext\trust\trline\trtext\n");
    for (int i = 0, shown = 0; i < npr; i++) {
        if (i && pr[i].n != pr[i - 1].n) shown = 0;
        if (shown++ >= 6) continue;
        Pair *x = &pr[i];
        fprintf(c, "%d\t%s|%s\tpair%d\t%s\t%d\t%s\t%s\t%d\t%s\n", x->n + 1, nm[x->n].mod, nm[x->n].used, x->strength, x->tsp, x->oline, x->otext, x->rsp, x->rline, x->rtext);
    }
    walk(repo, "crates");
    qsort(rlist, (size_t)nrl, sizeof *rlist, cmps);
    for (int r = 0; r < nrl; r++) {
        Src s;
        if (!load(&s, repo, rlist[r])) continue;
        for (int i = 0; i < s.n; i++) {
            const char *l = s.l[i];
            while (*l == ' ') l++;
            if (strncmp(l, "///", 3) && strncmp(l, "//!", 3)) continue;
            for (int k = 0; k < nnm; k++) {
                char a[140], b[100];
                const char *bare = !strncmp(nm[k].mod, "node:", 5) ? nm[k].mod + 5 : nm[k].mod;
                const char *sl = strchr(bare, '/');
                snprintf(a, sizeof a, "%.*s.%s", sl ? (int)(sl - bare) : (int)strlen(bare), bare, nm[k].used);
                snprintf(b, sizeof b, "`%s", nm[k].used);
                if (!(word(l, a) || (strstr(l, b) && (strstr(l, "ode's") || strstr(l, "node:"))))) continue;
                char tx[120], item[120] = "-";
                clip(tx, 100, l);
                for (int j = i + 1; j < s.n && j < i + 25; j++) {
                    const char *q = s.l[j];
                    while (*q == ' ') q++;
                    if (!strncmp(q, "///", 3) || !strncmp(q, "#[", 2) || !strncmp(q, "//!", 3) || !*q) continue;
                    clip(item, 90, q);
                    break;
                }
                if (nm[k].docs++ < 4) fprintf(c, "%d\t%s|%s\tdoc\t-\t0\t%s\t%s\t%d\t%s\n", k + 1, nm[k].mod, nm[k].used, tx, rlist[r], i + 1, item);
            }
        }
    }
    fclose(c);

    /* greedy cover: the ported files that show the most not yet covered names */
    FILE *g = out_open(lane, "standin-files.tsv");
    fprintf(g, "rust\tnames_new\tnames(n:line)\n");
    static char cov[200];
    for (int round = 0; round < 45; round++) {
        const char *best = NULL;
        int bn = 0;
        for (int r = 0; r < nrow; r++) {
            const char *path = rs[row[r].rs].path;
            int n = 0;
            for (int i = 0; i < npr; i++) if (pr[i].strength == 3 && !cov[pr[i].n] && pr[i].rsp == path) n++;
            if (n > bn || (n == bn && n && strcmp(path, best) < 0)) { bn = n; best = path; }
        }
        if (!bn) break;
        fprintf(g, "%s\t%d\t", best, bn);
        for (int i = 0; i < npr; i++) if (pr[i].strength == 3 && !cov[pr[i].n] && pr[i].rsp == best) { fprintf(g, "%d:%d ", pr[i].n + 1, pr[i].rline); cov[pr[i].n] = 1; }
        fprintf(g, "\n");
    }
    fclose(g);

    int skip = 0, p3 = 0, p1 = 0, doc = 0, none = 0, callers0 = 0;
    FILE *s = out_open(lane, "standin-names.tsv");
    fprintf(s, "n\tkey\tfiles\tcalls\tported_callers\tpair3\tpair1\tdocs\n");
    for (int k = 0; k < nnm; k++) {
        fprintf(s, "%d\t%s|%s\t%d\t%d\t%d\t%d\t%d\t%d\n", k + 1, nm[k].mod, nm[k].used, nm[k].files, nm[k].calls, nm[k].callers, nm[k].p3, nm[k].p1, nm[k].docs);
        if (nm[k].calls < 3 && nm[k].files < 2) { skip++; continue; }
        if (nm[k].p3) p3++; else if (nm[k].p1) p1++; else if (nm[k].docs) doc++; else none++;
        callers0 += !nm[k].callers;
    }
    fclose(s);
    printf("names %d; ported ledger files %d; below the threshold %d; of the rest: with a same-function pair %d, only a same-file pair %d, only a doc line %d, nothing %d; with no ported caller %d\n",
           nnm, ledger_ported, skip, p3, p1, doc, none, callers0);

    /* the merged table */
    snprintf(p, sizeof p, "%s/standin-judged.tsv", lane);
    in = fopen(p, "r");
    if (!in) return 0;
    static char *jl[200][7];
    int bad = 0, weak = 0;
    for (int i = 0; fgets(line, sizeof line, in); i++) {
        if (!i || split(line, f, 7) < 7) continue;
        int k = atoi(f[0]) - 1;
        if (k < 0 || k >= nnm) { printf("BAD n %s\n", f[0]); bad++; continue; }
        for (int j = 0; j < 7; j++) jl[k][j] = strdup(f[j]);
    }
    fclose(in);
    FILE *o = out_open(lane, "stand-ins.tsv");
    fprintf(o, "n\tmodule\tused\tfiles\tcall_sites\tverdict\treach\tcrate\tfile\tline\titem\tevidence\n");
    static const char *V[] = { "HAS", "HAS-STD", "PARTLY", "NONE FOUND", "NOT LOOKED UP" };
    int vn[5] = { 0 }; long vc[5] = { 0 };
    for (int k = 0; k < nnm; k++) {
        const char *v = jl[k][1], *file = "-", *item = "-", *ev = "-";
        int ln = 0;
        if (v) { file = jl[k][2]; ln = atoi(jl[k][3]); item = jl[k][4]; ev = jl[k][5]; }
        if (!v) v = nm[k].calls < 3 && nm[k].files < 2 ? "NOT LOOKED UP" : "MISSING VERDICT";
        int vi = -1;
        for (int i = 0; i < 5; i++) if (!strcmp(v, V[i])) vi = i;
        if (vi < 0) { printf("NO VERDICT n=%d %s|%s\n", k + 1, nm[k].mod, nm[k].used); bad++; }
        else { vn[vi]++; vc[vi] += nm[k].calls; }
        /* anchor: the cited line of the port must hold the item's text */
        if (strcmp(file, "-")) {
            Src r;
            if (!load(&r, repo, file) || ln < 1 || ln > r.n || !strstr(r.l[ln - 1], item)) { printf("ANCHOR n=%d %s:%d does not hold %s\n", k + 1, file, ln, item); bad++; }
        }
        char crate[48] = "-";
        if (!strncmp(file, "crates/", 7)) snprintf(crate, sizeof crate, "%.*s", (int)strcspn(file + 7, "/"), file + 7);
        char full[700];
        snprintf(full, sizeof full, "%s", ev);
        /* a pair verdict names its original side: a ported original whose port is the cited file */
        if (!strncmp(ev, "pair", 4)) {
            const Pair *best = NULL;
            for (int i = 0; i < npr; i++) if (pr[i].n == k && !strcmp(pr[i].rsp, file) && (!best || pr[i].strength > best->strength)) best = &pr[i];
            if (best) snprintf(full, sizeof full, "%s | original %s:%d", ev, best->tsp, best->oline);
            else {
                /* the port's file does the work for a sibling name: its original is the file's ledger row */
                const char *o2 = NULL;
                for (int r = 0; r < nrow; r++) if (!strcmp(rs[row[r].rs].path, file)) o2 = ts[row[r].ts].path;
                if (o2) { snprintf(full, sizeof full, "%s | original %s (call not found by the tool)", ev, o2); weak++; }
                else { printf("NO PAIR n=%d %s\n", k + 1, file); bad++; }
            }
        }
        fprintf(o, "%d\t%s\t%s\t%d\t%d\t%s\t%s\t%s\t%s\t%d\t%s\t%s\n", k + 1, nm[k].mod, nm[k].used, nm[k].files, nm[k].calls, v, v && jl[k][6] ? jl[k][6] : "-", crate, file, ln, item, full);
    }
    fclose(o);
    for (int i = 0; i < 5; i++) printf("%s: %d names, %ld call sites\n", V[i], vn[i], vc[i]);
    printf("problems %d, pair verdicts whose call the tool did not find %d\n", bad, weak);
    return 0;
}
