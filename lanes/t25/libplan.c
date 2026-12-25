/* Run 7, deliverable 2: the move list and the plan.
 *   tcc -Wall -Werror -run libplan.c LANE_DIR COMMIT
 * Reads  fn-candidates.tsv (fnscan.c), fn-calls.tsv and crate-deps.tsv
 *        (fncalls.c), plan-judged.tsv and twin-cases.tsv (the lane's verdicts),
 *        plan-needs.tsv, plan-proposal.md (the lane's proposal), stand-ins.tsv.
 * A row whose note starts with `read:` was read; its needs are the standard
 * library unless plan-needs.tsv says more. Every other row: NOT READ.
 * A name of stand-ins.tsv out of reach whose item has no row: NOT REACHED.
 * Writes library-plan.tsv and LIBRARY-PLAN.md.
 * Every candidate needs exactly one judged row and the other way round: else the
 * tool stops. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { char *f[10]; int calls, tests; char *by; int judged; char role, action; char *note; char place[300]; int line; const char *can, *needs; } Row;
static int was_read(const Row *x) { return !strncmp(x->note, "read:", 5); }
static Row r[400];
static int nr;

static void die(const char *m, const char *a) { fprintf(stderr, "libplan: %s %s\n", m, a); exit(2); }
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
static int split(char *l, char sep, char **f, int max) {
    int n = 0;
    for (char *s = l; s && n < max;) {
        f[n++] = s;
        s = n < max ? strchr(s, sep) : NULL;
        if (s) *s++ = 0;
    }
    return n;
}
/* first sentence */
static void sentence(const char *d, char *o, size_t cap) {
    size_t i = 0;
    for (; d[i] && i + 1 < cap; i++) {
        o[i] = d[i] == '|' ? '/' : d[i];
        if (d[i] == '.' && (d[i + 1] == ' ' || !d[i + 1]) && !(i >= 3 && !strncmp(d + i - 3, "e.g", 3))) { i++; break; }
    }
    o[i] = 0;
}
static const char *node_of(const char *family) {
    if (!strncmp(family, "path.", 5)) return "node:path";
    if (!strncmp(family, "fs.", 3)) return "node:fs";
    return "node:os";
}
static int calls_total(const Row *x) { return x->calls; }
static int cmp(const void *a, const void *b) {
    const Row *x = a, *y = b;
    int d = strcmp(x->f[0], y->f[0]);
    if (d) return d;
    if (calls_total(x) != calls_total(y)) return calls_total(y) - calls_total(x);
    d = strcmp(x->place, y->place);
    return d ? d : x->line - y->line;
}
static const char *reach(const Row *x) {
    const char *deps = " zc-rt zc-json zc-schema zc-regex zc-shared zc-provider zc-provider-node zc-libs zc-net ";
    char c[80];
    snprintf(c, sizeof c, " %s ", x->f[2]);
    if (!strcmp(x->f[2], "zc-services")) return "own crate";
    if (strcmp(x->f[6], "pub")) return "private";
    return strstr(deps, c) ? "in reach" : "outside";
}
static const char *role_name(char c) { return c == 'I' ? "ITEM" : c == 'T' ? "TWIN" : "NOT"; }
static const char *action_name(char c) {
    return c == 'M' ? "MOVE" : c == 'F' ? "FALLS" : c == 'R' ? "READ FIRST" : c == 'K' ? "KEEP" : "-";
}

int main(int argc, char **argv) {
    if (argc != 3) die("usage: LANE_DIR", "COMMIT");
    const char *lane = argv[1];
    char *s, *l, *f[12];
    s = slurp(lane, "fn-candidates.tsv");
    nextline(&s);
    while ((l = nextline(&s))) {
        if (nr == 400) die("too many", "");
        Row *x = &r[nr];
        if (split(l, '\t', x->f, 10) < 10) die("candidate row", l);
        x->line = atoi(x->f[4]);
        const char *rel = strstr(x->f[3], "/src/");
        snprintf(x->place, sizeof x->place, "%s:%s", x->f[2], rel ? rel + 5 : x->f[3]);
        int dup = 0;
        for (int i = 0; i < nr; i++) if (r[i].line == x->line && !strcmp(r[i].place, x->place)) dup = 1;
        if (!dup) nr++;
    }
    s = slurp(lane, "fn-calls.tsv");
    nextline(&s);
    while ((l = nextline(&s))) {
        if (split(l, '\t', f, 8) < 8) die("calls row", l);
        for (int i = 0; i < nr; i++)
            if (r[i].line == atoi(f[1]) && !strcmp(r[i].f[3], f[0])) { r[i].calls = atoi(f[4]); r[i].tests = atoi(f[5]); r[i].by = f[6]; }
    }
    s = slurp(lane, "plan-judged.tsv");
    nextline(&s);
    while ((l = nextline(&s))) {
        if (split(l, '|', f, 5) < 5) die("judged row", l);
        int hit = 0;
        for (int i = 0; i < nr; i++)
            if (r[i].line == atoi(f[1]) && !strcmp(r[i].place, f[0])) { r[i].judged++; r[i].role = f[2][0]; r[i].action = f[3][0]; r[i].note = f[4]; hit = 1; }
        if (!hit) die("judged row without a candidate:", f[0]);
    }
    for (int i = 0; i < nr; i++)
        if (r[i].judged != 1 || !r[i].by) die("candidate not judged once or not counted:", r[i].place);
    for (int i = 0; i < nr; i++) {
        r[i].can = was_read(&r[i]) ? "yes" : "NOT JUDGED";
        r[i].needs = was_read(&r[i]) ? "standard library only" : "NOT READ";
    }
    s = slurp(lane, "plan-needs.tsv");
    nextline(&s);
    while ((l = nextline(&s))) {
        if (split(l, '|', f, 4) < 4) die("needs row", l);
        int hit = 0;
        for (int i = 0; i < nr; i++)
            if (r[i].line == atoi(f[1]) && !strcmp(r[i].place, f[0])) {
                if (!was_read(&r[i])) die("needs said for a body not read:", f[0]);
                r[i].can = f[2]; r[i].needs = f[3]; hit = 1;
            }
        if (!hit) die("needs row without a candidate:", f[0]);
    }
    qsort(r, (size_t)nr, sizeof r[0], cmp);
    int nread = 0, iread = 0;
    for (int i = 0; i < nr; i++)
        if (r[i].role != 'N' && was_read(&r[i])) { nread++; iread += r[i].role == 'I'; }
    /* coverage of the names run 6 has out of reach */
    static char cov[40000];
    size_t cu = 0;
    int names = 0, covered = 0, own = 0, unreached = 0;
    char *stand = slurp(lane, "stand-ins.tsv");
    s = stand;
    nextline(&s);
    while ((l = nextline(&s))) {
        if (split(l, '\t', f, 12) < 12) die("stand-ins row", l);
        if (strcmp(f[6], "outside") && strcmp(f[6], "private")) continue;
        char c[80];
        snprintf(c, sizeof c, " %s ", f[7]);
        if (!strcmp(f[6], "outside") && strstr(" zc-rt zc-json zc-schema zc-regex zc-shared zc-provider zc-provider-node zc-libs zc-net ", c)) continue;
        names++;
        const char *state = "NOT REACHED";
        for (int i = 0; i < nr; i++)
            if (r[i].line == atoi(f[9]) && !strcmp(r[i].f[3], f[8]) && r[i].role != 'N') state = "in the table";
        if (!strcmp(f[7], "zc-services")) state = "already in zc-services, no move";
        if (!strcmp(state, "in the table")) covered++;
        else if (!strcmp(state, "NOT REACHED")) unreached++;
        else own++;
        cu += (size_t)snprintf(cov + cu, sizeof cov - cu, "| %s | %s | %s | %s %s | %s |\n", f[1], f[2], f[5], f[8], f[9], state);
    }

    FILE *o = out(lane, "library-plan.tsv");
    fprintf(o, "role\taction\tnode_module\tfunction\tcrate\tfile\tline\tvisibility\tservices_reach\tcalls\ttest_calls\tcalls_by_crate\tfound_by\tsignature\tdoc_first_sentence\tnote\tbody\tcan_move_to_zc_libs\tcalls_that_zc_libs_lacks\n");
    int ni = 0, nt = 0, nn = 0, am = 0, af = 0, ar = 0, ak = 0;
    for (int i = 0; i < nr; i++) {
        Row *x = &r[i];
        char d[200];
        sentence(x->f[9], d, sizeof d);
        ni += x->role == 'I'; nt += x->role == 'T'; nn += x->role == 'N';
        if (x->role == 'N') continue;
        am += x->action == 'M'; af += x->action == 'F'; ar += x->action == 'R'; ak += x->action == 'K';
        fprintf(o, "%s\t%s\t%s\t%s\t%s\t%s\t%d\t%s\t%s\t%d\t%d\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n", role_name(x->role), action_name(x->action),
                node_of(x->f[0]), x->f[0], x->f[2], x->f[3], x->line, x->f[6], reach(x), x->calls, x->tests, x->by, x->f[1], x->f[8], d, x->note,
                was_read(x) ? "READ, NOT RUN" : "NOT READ", x->can, x->needs);
    }
    fclose(o);

    o = out(lane, "LIBRARY-PLAN.md");
    fprintf(o, "# What the shared library crate must gain before the services are ported\n\n");
    fprintf(o, "RESTS ON: %d items (%d of them with the body read) and %d twins; %d of the %d writings were read, the other %d are NOT READ and nothing is said of what they answer. ", ni, iread, nt, nread, ni + nt, ni + nt - nread);
    fprintf(o, "Nothing was run. %d names of run 6 are out of the services' reach or private: %d have their item in the table, %d stand in zc-services already, %d NOT REACHED.\n\n", names, covered, own, unreached);
    fprintf(o, "Written by lanes/t25/libplan.c at commit %s: `tcc -Wall -Werror -run lanes/t25/libplan.c lanes/t25 %s`, after\n", argv[2], argv[2]);
    fprintf(o, "`fnscan.c REPO lanes/t25` (candidates by name or doc comment) and `fncalls.c REPO lanes/t25` (call sites, crate table).\n");
    fprintf(o, "All rows: library-plan.tsv. Verdicts: plan-judged.tsv. Nothing of the port was compiled or run.\n\n");
    fprintf(o, "Candidates %d: items run 6 stands a node name for %d, twins (further writings) %d, not a writing %d.\n", nr, ni, nt, nn);
    fprintf(o, "Actions over items and twins: MOVE %d, FALLS to the library %d, READ FIRST %d, KEEP %d.\n\n", am, af, ar, ak);
    fprintf(o, "HOW CALLS ARE COUNTED (by names and paths, not by a compile): `name(` in the own file; `name(` in a file whose `use` binds it from that module; `module::name(` anywhere; the same through one `pub use`. Method calls and a function handed over as a value are not counted. Tests are apart. A private function is counted in its own file.\n");
    fprintf(o, "WHAT THE SEARCH CANNOT SEE: a writing under another name whose doc names no node function, and node behaviour written inline.\n\n");
    fprintf(o, "## The move list: the items run 6 stands a node name for\n\n");
    fprintf(o, "Whether each can move and what it calls that zc-libs lacks (read, not run):\n\n| item | can move to zc-libs | calls that zc-libs lacks |\n|---|---|---|\n");
    for (int i = 0; i < nr; i++)
        if (r[i].role == 'I') fprintf(o, "| %s %d | %s | %s |\n", r[i].place, r[i].line, r[i].can, r[i].needs);
    fprintf(o, "\n");
    fprintf(o, "| function | crate, file, line | signature | reach | calls (tests) | by crate | action | note |\n|---|---|---|---|---|---|---|---|\n");
    for (int i = 0; i < nr; i++) {
        Row *x = &r[i];
        if (x->role != 'I') continue;
        fprintf(o, "| %s | %s %d | `%s` | %s | %d (%d) | %s | %s | %s |\n", x->f[0], x->place, x->line, x->f[8], reach(x), x->calls,
                x->tests, x->by, action_name(x->action), x->note);
    }
    fprintf(o, "\nTheir doc comments, first sentence:\n\n");
    for (int i = 0; i < nr; i++) {
        Row *x = &r[i];
        char d[200];
        if (x->role != 'I') continue;
        sentence(x->f[9], d, sizeof d);
        fprintf(o, "- %s %d: %s\n", x->place, x->line, d);
    }
    fprintf(o, "\n## The names of run 6 that are out of reach, and where each is\n\n| module | name | verdict | item | state |\n|---|---|---|---|---|\n%s", cov);
    fprintf(o, "\n## Which crate depends on which (the `[dependencies]` of each Cargo.toml)\n\n| crate | port crates |\n|---|---|\n");
    s = slurp(lane, "crate-deps.tsv");
    nextline(&s);
    while ((l = nextline(&s))) {
        if (split(l, '\t', f, 2) < 2) die("deps row", l);
        fprintf(o, "| %s | %s |\n", f[0], f[1]);
    }
    fprintf(o, "\n## The twins: writings per node function\n\n| function | writings (items and twins) | of them out of the services' reach or private | call sites |\n|---|---|---|---|\n");
    for (int i = 0; i < nr;) {
        int j = i, w = 0, far = 0, c = 0;
        for (; j < nr && !strcmp(r[j].f[0], r[i].f[0]); j++) {
            if (r[j].role == 'N') continue;
            w++;
            c += r[j].calls;
            far += !strcmp(reach(&r[j]), "outside") || !strcmp(reach(&r[j]), "private");
        }
        if (w) fprintf(o, "| %s | %d | %d | %d |\n", r[i].f[0], w, far, c);
        i = j;
    }
    fprintf(o, "\n## Every writing, with its place\n\nTwo writings of one function are a pair. READ = READ, NOT RUN; the verdict is the note. NOT READ = found by name or doc comment only.\n\n| function | crate, file, line | found by | body | verdict or note |\n|---|---|---|---|---|\n");
    for (int i = 0; i < nr; i++)
        if (r[i].role != 'N')
            fprintf(o, "| %s | %s %d | %s | %s | %s |\n", r[i].f[0], r[i].place, r[i].line, r[i].f[1], was_read(&r[i]) ? "READ" : "NOT READ", r[i].note);
    fprintf(o, "\n## Do the twins answer the same: READ, NOT RUN\n\nEvery cell below is derived from reading the body; no line of the port was run. join, resolve and dirname are the three functions whose writings have the most call sites; basename and normalize are added.\n\n");
    s = slurp(lane, "twin-cases.tsv");
    int head = 1;
    while ((l = nextline(&s))) {
        if (split(l, '\t', f, 8) < 8) die("case row", l);
        fprintf(o, "| %s | %s | %s | %s | %s | %s | %s | %s |\n", f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7]);
        if (head) fprintf(o, "|---|---|---|---|---|---|---|---|\n");
        head = 0;
    }
    fprintf(o, "\n\"(empty)\" is the empty text. What node itself answers was not probed here: where a row says DIFFERS, it differs from the other writings.\n\n");
    fputs(slurp(lane, "plan-proposal.md"), o);
    fclose(o);
    printf("candidates %d items %d twins %d not %d move %d falls %d read %d keep %d\n", nr, ni, nt, nn, am, af, ar, ak);
    return 0;
}
