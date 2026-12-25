/* Run 7, deliverable 1: the port queue of the services judged by NAMES and REACH.
 *   tcc -Wall -Werror -run ready.c ROOT REPO LANE_DIR COMMIT
 * Reads  REPO/lanes/t24/PORT-QUEUE.tsv, REPO/lanes/t24/replacement-needs.tsv,
 *        LANE_DIR/stand-ins.tsv, REPO/crates/zc-services/Cargo.toml and the
 *        416 queue files under ROOT.
 * Writes LANE_DIR/stand-in-ready.tsv, stand-in-shopping.tsv, stand-in-counts.tsv,
 *        STAND-INS.md.
 * USE: an import statement of a judged module binds the name and the bound word
 * stands in the file's code (comments, string bodies and import statements
 * blanked). CALL: the word is followed by `(` (a `<...>` may stand between).
 * OK NAME: verdict HAS-STD, or HAS with reach std or lib.
 * REACH: stand-ins.tsv's, except that `outside` becomes `lib` when the item's
 * crate is in the [dependencies] of zc-services as they stand now. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>

#define MAXN 130
#define MAXQ 500
typedef struct {
    char mod[32], used[80], verdict[24], reach[12], was[12], crate[40], item[120];
    int sfiles, scalls;               /* stand-ins.tsv */
    int nfiles, ncalls;               /* replacement-needs.tsv */
    int files, calls, typeonly;       /* own count over the queue */
    int free_f, free_l, alone_f, alone_l, block_f, block_l;
    int out;                          /* not OK */
    int notname;                      /* stand-in-notnames.tsv: never counted */
} Name;
typedef struct {
    int pos, lines, ready_mod, skel, norow;
    char *path, *col17;
    unsigned char use[MAXN];
    int nuse, nout;
} QFile;
static Name nm[MAXN];
static int nnm;
static QFile q[MAXQ];
static int nq;
static int dyn_other_files;

static void die(const char *m, const char *a) {
    fprintf(stderr, "ready: %s %s\n", m, a);
    exit(2);
}
static char *slurp(const char *dir, const char *rel) {
    char p[2048];
    snprintf(p, sizeof p, "%s/%s", dir, rel);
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
static FILE *out(const char *dir, const char *rel) {
    char p[2048];
    snprintf(p, sizeof p, "%s/%s", dir, rel);
    FILE *f = fopen(p, "wb");
    if (!f) die("cannot write", p);
    return f;
}
static char *nextline(char **s) {
    char *l = *s;
    if (!l || !*l) return NULL;
    char *e = strchr(l, '\n');
    if (e) *e++ = 0;
    *s = e;
    return l;
}
static int split(char *l, char **f, int max) {
    int n = 0;
    for (char *s = l; s && n < max;) {
        f[n++] = s;
        s = strchr(s, '\t');
        if (s) *s++ = 0;
    }
    return n;
}
static int idc(char c) { return isalnum((unsigned char)c) || c == '_' || c == '$'; }
static int list_count(const char *s) {
    if (!*s) return 0;
    int n = 1;
    for (; (s = strstr(s, "; ")); s += 2) n++;
    return n;
}

/* comments, string bodies, template text and regex bodies become spaces */
static void blank_code(char *t) {
    int depth = 0, stack[64], brace = 0;
    char last = 0;
    size_t i = 0;
#define B(k) do { if (t[k] != '\n') t[k] = ' '; } while (0)
    while (t[i]) {
        char c = t[i];
        if (c == '/' && t[i + 1] == '/') {
            while (t[i] && t[i] != '\n') { B(i); i++; }
            continue;
        }
        if (c == '/' && t[i + 1] == '*') {
            B(i); B(i + 1); i += 2;
            while (t[i] && !(t[i] == '*' && t[i + 1] == '/')) { B(i); i++; }
            if (t[i]) { B(i); B(i + 1); i += 2; }
            continue;
        }
        if (c == '"' || c == '\'') {
            i++;
            while (t[i] && t[i] != c && t[i] != '\n') {
                if (t[i] == '\\' && t[i + 1]) { B(i); i++; }
                B(i); i++;
            }
            if (t[i] == c) i++;
            last = '"';
            continue;
        }
        if (c == '`' || (c == '}' && depth && stack[depth - 1] == brace)) {
            if (c == '}') depth--;
            i++;
            while (t[i] && t[i] != '`') {
                if (t[i] == '\\' && t[i + 1]) { B(i); i++; B(i); i++; continue; }
                if (t[i] == '$' && t[i + 1] == '{') {
                    if (depth == 64) die("template nesting", "");
                    stack[depth++] = brace;
                    i += 2;
                    break;
                }
                B(i); i++;
            }
            if (t[i] == '`') { i++; last = '"'; } else last = '(';
            continue;
        }
        if (c == '/' && (!last || strchr("(,=:[!&|?{};+-*%>~^", last))) {
            int cls = 0;
            size_t j = i + 1;
            while (t[j] && t[j] != '\n' && (cls || t[j] != '/')) {
                if (t[j] == '\\' && t[j + 1]) j++;
                else if (t[j] == '[') cls = 1;
                else if (t[j] == ']') cls = 0;
                j++;
            }
            if (t[j] == '/') {
                for (size_t k = i + 1; k < j; k++) B(k);
                i = j + 1;
                last = '"';
                continue;
            }
        }
        if (c == '{') brace++;
        if (c == '}') brace--;
        if (!isspace((unsigned char)c)) last = c;
        i++;
    }
#undef B
}

typedef struct { char mod[64], name[80], local[80]; int whole, typ; } Bind;
static Bind bd[600];
static int nbd;
static void bind_add(const char *mod, const char *name, const char *local, int whole, int typ) {
    if (nbd == 600) die("too many bindings", mod);
    Bind *b = &bd[nbd++];
    snprintf(b->mod, sizeof b->mod, "%s", mod);
    snprintf(b->name, sizeof b->name, "%s", name);
    snprintf(b->local, sizeof b->local, "%s", local);
    b->whole = whole;
    b->typ = typ;
}
static const char *ident(const char *s, const char *e, char *o, size_t cap) {
    while (s < e && !idc(*s)) s++;
    size_t n = 0;
    while (s < e && idc(*s)) { if (n + 1 < cap) o[n++] = *s; s++; }
    o[n] = 0;
    return s;
}
/* raw text -> bindings; the statements are blanked in `code` */
static void imports(const char *raw, char *code) {
    nbd = 0;
    for (const char *l = raw; *l;) {
        const char *s = l;
        while (*s == ' ' || *s == '\t') s++;
        const char *next = strchr(l, '\n');
        next = next ? next + 1 : l + strlen(l);
        int imp = !strncmp(s, "import", 6) && (s[6] == ' ' || s[6] == '{' || s[6] == '\n');
        int exp = !strncmp(s, "export", 6) && s[6] == ' ' &&
                  (s[7] == '{' || s[7] == '*' || !strncmp(s + 7, "type {", 6) || !strncmp(s + 7, "type *", 6));
        if ((!imp && !exp) || code[s - raw] != *s) { l = next; continue; }
        const char *p = s + 6, *q1 = NULL;
        while (*p && *p != '"' && *p != '\'' && *p != ';') {
            if (p[0] == '/' && p[1] == '/') { while (*p && *p != '\n') p++; continue; }
            if (p[0] == '/' && p[1] == '*') { p += 2; while (*p && !(p[0] == '*' && p[1] == '/')) p++; if (*p) p += 2; continue; }
            p++;
        }
        if (*p != '"' && *p != '\'') { l = next; continue; }
        q1 = p + 1;
        const char *q2 = strchr(q1, *p);
        if (!q2) { l = next; continue; }
        char mod[64];
        snprintf(mod, sizeof mod, "%.*s", (int)(q2 - q1), q1);
        for (const char *k = s; k <= q2; k++) if (code[k - raw] != '\n') code[k - raw] = ' ';
        if (imp) {
            const char *a = s + 6, *end = p;
            char clause[65536];
            size_t n = 0;
            while (a < end && n + 1 < sizeof clause) {
                if (a[0] == '/' && a[1] == '/') { while (a < end && *a != '\n') a++; continue; }
                if (a[0] == '/' && a[1] == '*') { a += 2; while (a < end && !(a[0] == '*' && a[1] == '/')) a++; a += 2; continue; }
                clause[n++] = *a == '\n' ? ' ' : *a;
                a++;
            }
            clause[n] = 0;
            char *from = NULL;
            for (char *f = clause; (f = strstr(f, "from")); f += 4)
                if ((f == clause || !idc(f[-1])) && !idc(f[4])) from = f;
            if (from) *from = 0;
            char *c = clause;
            while (*c == ' ') c++;
            int typ = 0;
            if (!strncmp(c, "type ", 5)) { typ = 1; c += 5; }
            char *br = strchr(c, '{');
            char *star = strstr(c, "* as ");
            char w[80];
            if (star) {
                ident(star + 5, star + strlen(star), w, sizeof w);
                bind_add(mod, "", w, 1, typ);
            }
            char *stop = br ? br : star ? star : c + strlen(c);
            ident(c, stop, w, sizeof w);
            if (*w) bind_add(mod, "", w, 1, typ);
            if (br) {
                char *e = strchr(br, '}');
                if (!e) die("open brace in import", mod);
                for (char *x = br + 1; x < e;) {
                    char *comma = memchr(x, ',', (size_t)(e - x));
                    char *xe = comma ? comma : e;
                    char a1[80], a2[80], a3[80];
                    const char *r = ident(x, xe, a1, sizeof a1);
                    r = ident(r, xe, a2, sizeof a2);
                    ident(r, xe, a3, sizeof a3);
                    int ty = typ;
                    if (!strcmp(a1, "type") && *a2 && strcmp(a2, "as")) {
                        ty = 1;
                        strcpy(a1, a2);
                        r = ident(x, xe, a2, sizeof a2);
                        r = ident(r, xe, a2, sizeof a2);
                        r = ident(r, xe, a2, sizeof a2);
                        ident(r, xe, a3, sizeof a3);
                    }
                    if (*a1) bind_add(mod, a1, !strcmp(a2, "as") && *a3 ? a3 : a1, 0, ty);
                    x = xe + 1;
                }
            }
        }
        const char *after = strchr(q2, '\n');
        l = after ? after + 1 : q2 + strlen(q2);
    }
}
static int same_mod(const char *have, const char *want) {
    if (!strcmp(have, want)) return 1;
    return !strncmp(want, "node:", 5) && !strcmp(have, want + 5);
}
/* occurrences of the dotted word w in code; returns count, adds call sites */
static int has_name(const char *mod, const char *used);
/* `name.seg` judged as a name of its own: the occurrence belongs to that one */
static int child_name(const char *mod, const char *used, const char *after) {
    if (*after != '.') return 0;
    size_t n = 1;
    while (idc(after[n])) n++;
    char full[200];
    snprintf(full, sizeof full, "%s%.*s", used, (int)n, after);
    return has_name(mod, full);
}
static int occurs(const char *code, const char *w, const char *mod, const char *used, int *calls) {
    size_t n = strlen(w);
    int hits = 0;
    for (const char *s = code; (s = strstr(s, w)); s++) {
        if (s > code && (idc(s[-1]) || (s[-1] == '.' && !(s - code > 2 && s[-2] == '.' && s[-3] == '.')))) continue;
        if (idc(s[n]) || child_name(mod, used, s + n)) continue;
        const char *a = s + n;
        while (isspace((unsigned char)*a)) a++;
        const char *b = s;
        while (b > code && isspace((unsigned char)b[-1])) b--;
        if (*a == ':' && b > code && (b[-1] == '{' || b[-1] == ',')) continue;
        hits++;
        if (*a == '<') {
            int d = 0;
            while (*a && *a != ';') {
                if (*a == '<') d++;
                if (*a == '>' && --d == 0) { a++; break; }
                a++;
            }
        }
        if (*a == '(') (*calls)++;
    }
    return hits;
}
static int has_name(const char *mod, const char *used) {
    for (int k = 0; k < nnm; k++) if (!strcmp(nm[k].mod, mod) && !strcmp(nm[k].used, used)) return 1;
    return 0;
}
static void scan(QFile *f, const char *root) {
    char *raw = slurp(root, f->path);
    char *code = strdup(raw);
    blank_code(code);
    imports(raw, code);
    int dyn = 0;
    for (const char *s = raw; (s = strstr(s, "import(\"node:")); s++)
        if (strncmp(s + 8, "node:sqlite\"", 12)) dyn = 1;
    dyn_other_files += dyn;
    for (int k = 0; k < nnm; k++) {
        Name *m = &nm[k];
        int hits = 0, calls = 0, value = 0;
        if (m->notname) continue;
        if (m->used[0] == '(') {
            for (const char *s = raw; (s = strstr(s, "(\"node:sqlite\")")); s++) {
                if (s - raw >= 6 && !strncmp(s - 6, "import", 6) && strncmp(s + 15, ".SQLInputValue", 14)) hits++;
                if (s - raw >= 7 && !strncmp(s - 7, "require", 7)) hits++;
            }
            value = hits > 0;
        } else if (!strncmp(m->used, "import(", 7)) {
            for (const char *s = raw; (s = strstr(s, "import(\"node:sqlite\").SQLInputValue")); s++) hits++;
        } else {
            char head[80], w[200];
            snprintf(head, sizeof head, "%s", m->used);
            char *dot = strchr(head, '.');
            const char *rest = dot ? m->used + (dot - head) : "";
            if (dot) *dot = 0;
            for (int b = 0; b < nbd; b++) {
                if (!same_mod(bd[b].mod, m->mod)) continue;
                if (bd[b].whole) {
                    size_t al = strlen(bd[b].local);
                    if (!strncmp(m->used, bd[b].local, al) && m->used[al] == '.') snprintf(w, sizeof w, "%s", m->used);
                    else {
                        snprintf(w, sizeof w, "%s.%s", bd[b].local, m->used);
                        if (strcmp(w, m->used) && has_name(m->mod, w)) continue;
                    }
                } else {
                    if (strcmp(bd[b].name, head)) continue;
                    snprintf(w, sizeof w, "%s%s", bd[b].local, rest);
                }
                int h = occurs(code, w, m->mod, m->used, &calls);
                hits += h;
                if (h && !bd[b].typ) value = 1;
            }
        }
        if (!hits) continue;
        f->use[k] = 1;
        f->nuse++;
        m->files++;
        m->calls += calls;
        if (!value) m->typeonly++;
    }
    free(raw);
    free(code);
}

static int rank(const Name *m) {
    if (!strcmp(m->verdict, "NONE FOUND")) return 4;
    if (!strcmp(m->verdict, "NOT LOOKED UP")) return 3;
    if (!strcmp(m->verdict, "PARTLY")) return 2;
    return m->out ? 1 : 0;
}
static const char *rank_name[] = { "OK", "OUT OF REACH", "PARTLY", "NOT LOOKED UP", "NONE FOUND" };
static const char *why(const Name *m) {
    return rank(m) == 1 ? (!strcmp(m->reach, "private") ? "private" : "outside") : rank_name[rank(m)];
}

/* groups that move together */
static const char *group(const Name *m) {
    if (!strcmp(m->mod, "node:path")) return "path functions (node:path)";
    if (!strcmp(m->mod, "node:crypto")) return "crypto names (node:crypto)";
    if (!strcmp(m->mod, "node:fs/promises")) return "promise file functions (node:fs/promises)";
    if (!strcmp(m->mod, "node:os")) return "operating system names (node:os)";
    if (!strcmp(m->mod, "node:fs")) return "sync file functions (node:fs)";
    if (!strcmp(m->mod, "node:child_process")) return "child processes (node:child_process)";
    if (!strcmp(m->mod, "node:sqlite")) return "sqlite (node:sqlite)";
    if (!strcmp(m->mod, "node-forge")) return "certificates (node-forge)";
    return m->mod;
}
static int order[MAXN], norder;
static int cmp_shop(const void *a, const void *b) {
    const Name *x = &nm[*(const int *)a], *y = &nm[*(const int *)b];
    if (x->free_l != y->free_l) return y->free_l - x->free_l;
    if (x->alone_l != y->alone_l) return y->alone_l - x->alone_l;
    if (x->block_l != y->block_l) return y->block_l - x->block_l;
    return *(const int *)a - *(const int *)b;
}
typedef struct { const char *name; int names, free_f, free_l, alone_f, alone_l, block_f, block_l, taken; } Grp;
static Grp g[40];
static int ng;
static int gi(const char *name) {
    for (int i = 0; i < ng; i++) if (!strcmp(g[i].name, name)) return i;
    g[ng].name = name;
    return ng++;
}
static int cmp_grp(const void *a, const void *b) {
    const Grp *x = a, *y = b;
    if (x->free_l != y->free_l) return y->free_l - x->free_l;
    if (x->block_l != y->block_l) return y->block_l - x->block_l;
    return strcmp(x->name, y->name);
}

int main(int argc, char **argv) {
    if (argc != 5) die("usage: ROOT REPO LANE_DIR", "COMMIT");
    const char *root = argv[1], *repo = argv[2], *lane = argv[3], *commit = argv[4];
    char *f[30];
    char *deps = slurp(repo, "crates/zc-services/Cargo.toml");
    char *d0 = strstr(deps, "[dependencies]");
    if (!d0) die("no [dependencies]", "zc-services");
    char *d1 = strstr(d0 + 1, "\n[");
    if (d1) *d1 = 0;

    char *t = slurp(lane, "stand-ins.tsv"), *s = t, *l;
    nextline(&s);
    while ((l = nextline(&s))) {
        if (split(l, f, 12) < 12) die("stand-ins row", l);
        if (nnm == MAXN) die("too many names", "");
        Name *m = &nm[nnm++];
        snprintf(m->mod, sizeof m->mod, "%s", f[1]);
        snprintf(m->used, sizeof m->used, "%s", f[2]);
        m->sfiles = atoi(f[3]);
        m->scalls = atoi(f[4]);
        snprintf(m->verdict, sizeof m->verdict, "%s", f[5]);
        snprintf(m->reach, sizeof m->reach, "%s", f[6]);
        snprintf(m->was, sizeof m->was, "%s", f[6]);
        snprintf(m->crate, sizeof m->crate, "%s", f[7]);
        snprintf(m->item, sizeof m->item, "%s", f[10]);
        char dep[64];
        snprintf(dep, sizeof dep, "\n%s = ", m->crate);
        if (!strcmp(m->reach, "outside") && strstr(d0, dep)) strcpy(m->reach, "lib");
        m->out = !(!strcmp(m->verdict, "HAS-STD") ||
                   (!strcmp(m->verdict, "HAS") && (!strcmp(m->reach, "std") || !strcmp(m->reach, "lib"))));
        m->nfiles = m->ncalls = -1;
    }
    t = slurp(repo, "lanes/t24/replacement-needs.tsv");
    s = t;
    nextline(&s);
    while ((l = nextline(&s))) {
        if (split(l, f, 12) < 6) die("needs row", l);
        for (int k = 0; k < nnm; k++)
            if (!strcmp(nm[k].mod, f[0]) && !strcmp(nm[k].used, f[3])) { nm[k].nfiles = atoi(f[4]); nm[k].ncalls = atoi(f[5]); }
    }
    t = slurp(repo, "lanes/t24/PORT-QUEUE.tsv");
    s = t;
    nextline(&s);
    while ((l = nextline(&s))) {
        if (split(l, f, 25) < 18) die("queue row", l);
        if (nq == MAXQ) die("too many queue rows", "");
        QFile *x = &q[nq++];
        x->pos = atoi(f[0]);
        x->path = f[2];
        x->lines = atoi(f[4]);
        x->skel = list_count(f[10]) + list_count(f[12]);
        x->norow = list_count(f[14]);
        x->col17 = f[16];
        x->ready_mod = !strcmp(f[17], "yes");
    }
    t = slurp(lane, "stand-in-notnames.tsv");
    s = t;
    nextline(&s);
    while ((l = nextline(&s))) {
        if (split(l, f, 3) < 3) die("notnames row", l);
        for (int k = 0; k < nnm; k++)
            if (!strcmp(nm[k].mod, f[0]) && !strcmp(nm[k].used, f[1])) nm[k].notname = 1;
    }
    for (int i = 0; i < nq; i++) scan(&q[i], root);

    /* sums */
    int tot_l = 0, rm_f = 0, rm_l = 0, rn_f = 0, rn_l = 0, gain_f = 0, gain_l = 0, lost_f = 0, lost_l = 0;
    int free_names_f = 0, free_names_l = 0, free_has_f = 0, free_has_l = 0, noreach_f = 0, noreach_l = 0;
    int worst_f[5] = { 0 }, worst_l[5] = { 0 }, none_f = 0, none_l = 0, mod_blocked_type = 0;
    FILE *o = out(lane, "stand-in-ready.tsv");
    fprintf(o, "pos\tpath\tlines\tready_by_modules\tready_by_names\tworst_verdict\tn_names\tn_blocking\tblocking_names\tskeleton_waits\tno_row_waits\tnames_used\n");
    for (int i = 0; i < nq; i++) {
        QFile *x = &q[i];
        int worst = 0, hasbad = 0, only_type = 1;
        for (int k = 0; k < nnm; k++) {
            if (!x->use[k]) continue;
            if (nm[k].out) x->nout++;
            if (rank(&nm[k]) > worst) worst = rank(&nm[k]);
            if (rank(&nm[k]) > 1) hasbad = 1;
        }
        (void)only_type;
        int ready = !x->nout && !x->skel && !x->norow;
        tot_l += x->lines;
        if (x->ready_mod) { rm_f++; rm_l += x->lines; }
        if (ready) { rn_f++; rn_l += x->lines; }
        if (ready && !x->ready_mod) { gain_f++; gain_l += x->lines; }
        if (!ready && x->ready_mod) { lost_f++; lost_l += x->lines; }
        if (!x->nout) { free_names_f++; free_names_l += x->lines; }
        if (!hasbad) { free_has_f++; free_has_l += x->lines; }
        if (!x->skel && !x->norow && !hasbad) { noreach_f++; noreach_l += x->lines; }
        if (!x->nuse) { none_f++; none_l += x->lines; }
        worst_f[worst]++;
        worst_l[worst] += x->lines;
        fprintf(o, "%d\t%s\t%d\t%s\t%s\t%s\t%d\t%d\t", x->pos, x->path, x->lines, x->ready_mod ? "yes" : "no",
                ready ? "yes" : "no", x->nuse ? rank_name[worst] : "-", x->nuse, x->nout);
        int first = 1;
        for (int k = 0; k < nnm; k++)
            if (x->use[k] && nm[k].out) {
                fprintf(o, "%s%s/%s [%s]", first ? "" : "; ", nm[k].mod, nm[k].used, why(&nm[k]));
                first = 0;
            }
        fprintf(o, "\t%d\t%d\t", x->skel, x->norow);
        first = 1;
        for (int k = 0; k < nnm; k++)
            if (x->use[k]) { fprintf(o, "%s%s/%s", first ? "" : "; ", nm[k].mod, nm[k].used); first = 0; }
        fprintf(o, "\n");
    }
    fclose(o);
    (void)mod_blocked_type;

    /* per name */
    for (int i = 0; i < nq; i++) {
        QFile *x = &q[i];
        for (int k = 0; k < nnm; k++) {
            if (!x->use[k] || !nm[k].out) continue;
            nm[k].block_f++;
            nm[k].block_l += x->lines;
            if (x->nout == 1) {
                nm[k].free_f++;
                nm[k].free_l += x->lines;
                if (!x->skel && !x->norow) { nm[k].alone_f++; nm[k].alone_l += x->lines; }
            }
        }
    }
    for (int k = 0; k < nnm; k++) if (nm[k].out && !nm[k].notname) order[norder++] = k;
    qsort(order, (size_t)norder, sizeof order[0], cmp_shop);
    o = out(lane, "stand-in-shopping.tsv");
    fprintf(o, "rank\tmodule\tname\twhy\tfreed_files\tfreed_lines\talone_files\talone_lines\tusing_files\tusing_lines\tcall_sites\tcrate\titem\n");
    for (int r = 0; r < norder; r++) {
        Name *m = &nm[order[r]];
        fprintf(o, "%d\t%s\t%s\t%s\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%s\t%s\n", r + 1, m->mod, m->used, why(m), m->free_f,
                m->free_l, m->alone_f, m->alone_l, m->block_f, m->block_l, m->calls, m->crate, m->item);
    }
    fclose(o);
    o = out(lane, "stand-in-counts.tsv");
    fprintf(o, "module\tname\tverdict\treach_run6\treach_now\tqueue_files\tqueue_calls\ttype_only_files\tneeds_files\tneeds_calls\trun6_files\trun6_calls\n");
    for (int k = 0; k < nnm; k++) {
        Name *m = &nm[k];
        fprintf(o, "%s\t%s\t%s\t%s\t%s\t%d\t%d\t%d\t%d\t%d\t%d\t%d\n", m->mod, m->used, m->verdict, m->was, m->reach,
                m->files, m->calls, m->typeonly, m->nfiles, m->ncalls, m->sfiles, m->scalls);
    }
    fclose(o);

    /* groups */
    for (int k = 0; k < nnm; k++) if (nm[k].out && !nm[k].notname) g[gi(group(&nm[k]))].names++;
    for (int i = 0; i < nq; i++) {
        QFile *x = &q[i];
        unsigned char in[40] = { 0 };
        int n = 0, last = -1;
        for (int k = 0; k < nnm; k++)
            if (x->use[k] && nm[k].out) {
                int j = gi(group(&nm[k]));
                if (!in[j]) { in[j] = 1; n++; last = j; }
            }
        for (int j = 0; j < ng; j++) if (in[j]) { g[j].block_f++; g[j].block_l += x->lines; }
        if (n == 1) {
            g[last].free_f++;
            g[last].free_l += x->lines;
            if (!x->skel && !x->norow) { g[last].alone_f++; g[last].alone_l += x->lines; }
        }
    }
    static Grp sorted[40];
    memcpy(sorted, g, sizeof g);
    qsort(sorted, (size_t)ng, sizeof sorted[0], cmp_grp);

    o = out(lane, "STAND-INS.md");
    fprintf(o, "# What the port already has, by name: the queue judged by names and reach\n\n");
    fprintf(o, "Written whole by lanes/t25/ready.c at commit %s:\n`tcc -Wall -Werror -run lanes/t25/ready.c ROOT REPO lanes/t25 %s`.\n", commit, commit);
    fprintf(o, "Inputs: lanes/t24/PORT-QUEUE.tsv, lanes/t24/replacement-needs.tsv, lanes/t25/stand-ins.tsv, crates/zc-services/Cargo.toml, the queue's files of the original.\n");
    fprintf(o, "Tables: stand-in-ready.tsv (one row per queue file), stand-in-shopping.tsv (one row per name that is not usable), stand-in-counts.tsv (own counts beside the others).\n\n");
    fprintf(o, "## The rule\n\n");
    fprintf(o, "A name is usable when its verdict is HAS-STD, or HAS with reach std or lib. A file is READY BY NAMES when every name it uses is usable and it waits on no skeleton (queue columns 11 and 13) and on no file of no row (column 15). The queue's column 17 (modules judged whole) is replaced by the names.\n");
    fprintf(o, "Verdicts are run 6's and rest on doc comments, pairs and reads as stand-ins.tsv says per row; nothing was run.\n\n");
    int moved = 0;
    for (int k = 0; k < nnm; k++) moved += strcmp(nm[k].was, nm[k].reach) != 0;
    fprintf(o, "REACH CORRECTED: zc-libs IS ALREADY in the [dependencies] of zc-services (with zc-rt, zc-shared, zc-provider, zc-provider-node, zc-net, zc-json, zc-schema, zc-regex). ");
    fprintf(o, "%d rows that run 6 wrote as `outside` stand in a crate that is a dependency and are counted `lib` here:", moved);
    for (int k = 0; k < nnm; k++)
        if (strcmp(nm[k].was, nm[k].reach)) fprintf(o, " %s/%s (%s, %s)", nm[k].mod, nm[k].used, nm[k].crate, nm[k].verdict);
    fprintf(o, ".\n\n## Sums\n\n| set | files | lines |\n|---|---|---|\n");
    fprintf(o, "| queue | %d | %d |\n", nq, tot_l);
    fprintf(o, "| READY by modules (queue column 18) | %d | %d |\n", rm_f, rm_l);
    fprintf(o, "| READY by names and reach | %d | %d |\n", rn_f, rn_l);
    fprintf(o, "| of these: not READY by modules (gained) | %d | %d |\n", gain_f, gain_l);
    fprintf(o, "| READY by modules, not by names and reach (lost) | %d | %d |\n", lost_f, lost_l);
    fprintf(o, "| READY by names if reach were no bar (PARTLY, NONE FOUND, NOT LOOKED UP still block) | %d | %d |\n", noreach_f, noreach_l);
    fprintf(o, "| free of every wait on a name (skeleton waits aside), reach counted | %d | %d |\n", free_names_f, free_names_l);
    fprintf(o, "| the same if reach were no bar | %d | %d |\n", free_has_f, free_has_l);
    fprintf(o, "| files that use none of the 122 names | %d | %d |\n\n", none_f, none_l);
    fprintf(o, "| worst verdict of a file's names | files | lines |\n|---|---|---|\n");
    for (int i = 4; i >= 0; i--)
        fprintf(o, "| %s%s | %d | %d |\n", rank_name[i], i ? "" : " (or no name)", worst_f[i], worst_l[i]);
    fprintf(o, "\n## Shopping list, single names (first 20 of %d)\n\n", norder);
    fprintf(o, "FREED: files whose ONLY unusable name is this one (they are free of every wait on a module if it stands). ALONE: of those, the files that wait on nothing else, so they become READY. USING: every file that uses it.\n\n");
    fprintf(o, "| rank | module | name | why | freed files | freed lines | alone files | alone lines | using files | using lines |\n|---|---|---|---|---|---|---|---|---|---|\n");
    for (int r = 0; r < norder && r < 20; r++) {
        Name *m = &nm[order[r]];
        fprintf(o, "| %d | %s | %s | %s | %d | %d | %d | %d | %d | %d |\n", r + 1, m->mod, m->used, why(m), m->free_f,
                m->free_l, m->alone_f, m->alone_l, m->block_f, m->block_l);
    }
    fprintf(o, "\n## Shopping list, by groups that move together\n\n");
    fprintf(o, "| group | unusable names | freed files | freed lines | alone files | alone lines | using files | using lines |\n|---|---|---|---|---|---|---|---|\n");
    for (int i = 0; i < ng; i++)
        fprintf(o, "| %s | %d | %d | %d | %d | %d | %d | %d |\n", sorted[i].name, sorted[i].names, sorted[i].free_f,
                sorted[i].free_l, sorted[i].alone_f, sorted[i].alone_l, sorted[i].block_f, sorted[i].block_l);
    fprintf(o, "\n## The groups taken one after the other\n\nEach step takes the group that frees the most further lines (greedy; ties: the group more lines use, then the name).\n\n");
    fprintf(o, "| step | group | free files after | free lines after | READY files after | READY lines after |\n|---|---|---|---|---|---|\n");
    static int have[40];
    for (int step = 1; step <= ng; step++) {
        int best = -1, bfl = -1, bul = -1, bff = 0, brf = 0, brl = 0;
        for (int c = 0; c < ng; c++) {
            if (have[c]) continue;
            int ff = 0, fl = 0, rf = 0, rl = 0;
            for (int i = 0; i < nq; i++) {
                int ok = 1;
                for (int k = 0; k < nnm && ok; k++)
                    if (q[i].use[k] && nm[k].out) { int j = gi(group(&nm[k])); ok = have[j] || j == c; }
                if (!ok) continue;
                ff++;
                fl += q[i].lines;
                if (!q[i].skel && !q[i].norow) { rf++; rl += q[i].lines; }
            }
            if (fl > bfl || (fl == bfl && g[c].block_l > bul)) { best = c; bfl = fl; bul = g[c].block_l; bff = ff; brf = rf; brl = rl; }
        }
        have[best] = 1;
        fprintf(o, "| %d | %s | %d | %d | %d | %d |\n", step, g[best].name, bff, bfl, brf, brl);
    }
    int differ = 0, mine_more = 0, sum_mf = 0, sum_mc = 0, sum_nf = 0, sum_nc = 0, missing = 0, zero = 0, typeonly = 0;
    for (int k = 0; k < nnm; k++) {
        Name *m = &nm[k];
        if (m->nfiles < 0) { missing++; continue; }
        sum_mf += m->files; sum_mc += m->calls; sum_nf += m->nfiles; sum_nc += m->ncalls;
        differ += m->files != m->nfiles || m->calls != m->ncalls;
        mine_more += m->files > m->nfiles;
        zero += !m->files;
        typeonly += m->typeonly;
    }
    fprintf(o, "\n## Own counts beside replacement-needs.tsv\n\n");
    fprintf(o, "Own count: the 416 queue files only; comments, string bodies and import statements blanked; a name is used where its bound word stands in code, a call where `(` follows.\n");
    fprintf(o, "replacement-needs.tsv: sum of files %d, of call sites %d. Own: files %d, call sites %d. Names that differ in either number: %d of %d (%d not in that table); names with more files in the own count: %d; names with no use in the queue: %d.\n", sum_nf, sum_nc, sum_mf, sum_mc, differ, nnm - missing, missing, mine_more, zero);
    fprintf(o, "Uses through a type-only import (file and name pairs): %d; they block like the others. Queue files with a dynamic import of a node module other than sqlite, whose names are not followed: %d.\n\n", typeonly, dyn_other_files);
    fprintf(o, "The 15 names with the largest difference in files (all rows: stand-in-counts.tsv):\n\n| module | name | own files | own calls | needs files | needs calls |\n|---|---|---|---|---|---|\n");
    static int done[MAXN];
    for (int n = 0; n < 15; n++) {
        int best = -1, bd2 = 0;
        for (int k = 0; k < nnm; k++) {
            if (done[k] || nm[k].nfiles < 0) continue;
            int d = abs(nm[k].nfiles - nm[k].files);
            if (d > bd2) { bd2 = d; best = k; }
        }
        if (best < 0) break;
        done[best] = 1;
        fprintf(o, "| %s | %s | %d | %d | %d | %d |\n", nm[best].mod, nm[best].used, nm[best].files, nm[best].calls, nm[best].nfiles, nm[best].ncalls);
    }
    fprintf(o, "\nNever counted (stand-in-notnames.tsv), though run 6 lists them:");
    for (int k = 0; k < nnm; k++) if (nm[k].notname) fprintf(o, " %s/%s", nm[k].mod, nm[k].used);
    fprintf(o, ". They are properties read from a local value that shares the name of an import.\n");
    fprintf(o, "\n## What this does not judge\n\nOnly the 122 names of the modules run 6 judged. A module the queue's run judged HAS whole (node:url, node:http and the others not in stand-ins.tsv) is taken as before, and its reach was NOT checked.\n");
    fclose(o);
    printf("queue %d/%d ready_modules %d/%d ready_names %d/%d gained %d/%d lost %d/%d noreach %d/%d unusable_names %d\n",
           nq, tot_l, rm_f, rm_l, rn_f, rn_l, gain_f, gain_l, lost_f, lost_l, noreach_f, noreach_l, norder);
    return 0;
}
