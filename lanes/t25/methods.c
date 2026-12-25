/* Deliverable 1: the members of each service contract and which of them the GUI
 * files call or read through the service accessor.
 *   tcc -Wall -Werror -run methods.c ROOT PKG_JQ LEDGER_TSV SERVICE_NAMES SERVICE_USE OUT_DIR
 * Writes into OUT_DIR:
 *   service-methods.tsv       one row per contract member, and one (WHOLE) row per service
 *   service-methods-sum.tsv   one row per service
 *   service-member-use.tsv    one row per (file, service, member), line of the first one
 * The resolver and the lexer are those of census_lib.h.
 *
 * MEMBERS: the depth-0 items of `interface I...Service { ... }` and of every
 * interface it extends. kind (assigned by rule): event = name is on<Upper>... or the
 * declared type holds `Event<`; method = a signature or a function type; else value.
 *
 * HOLDERS of a service in a file: its accessor field name; a use<Field>[View]()
 * call; and, ONE step only, a name assigned from one of these, a `field: name`
 * destructuring, or a name annotated `: I...Service`.
 * An occurrence of a holder is: a member (holder.m, holder?.m, holder!.m,
 * holder["m"], `{ m } = holder`), or nothing (declaration, property key, truth
 * test, hook dependency array, destructuring binding), or else WHOLE (handed on). */
#include "census_lib.h"

static void rec_call(int from, const char *spec, char kind, int t) { (void)from; (void)spec; (void)kind; (void)t; }

#define SRC "packages/services/src/"
#define MS 64
#define MM 2048
#define MA 24

typedef struct { char name[96], field[96]; int file, iline; } Svc;
static Svc sv[MS]; static int nsv;
typedef struct { int svc, line; char name[96]; char kind[8]; long gui, ui, screen; long area[MA]; } Mem;
static Mem mem[MM]; static int nmem;
static long body_lines[MS], body_end[MS], body_top[MS];
static char areas[MA][32]; static int nareas;
typedef struct { long uses, told, told_whole, whole_only, typeonly, bare, notmember, whole_ui, whole_screen; long warea[MA]; } Sum;
static Sum sum[MS];

static int *match;              /* bracket partner of a token */
static int *encl;               /* innermost open bracket around a token */
static int *tline;              /* line of a token, 0 when not found */

static void pairs(void) {
    free(match); free(encl);
    match = malloc(sizeof *match * (size_t)(ntk + 1));
    encl = malloc(sizeof *encl * (size_t)(ntk + 1));
    static int st[8192]; int n = 0;
    for (int i = 0; i < ntk; i++) {
        match[i] = -1;
        encl[i] = n ? st[n - 1] : -1;
        if (tk[i].t != 'p') continue;
        char c = tk[i].s[0];
        if ((c == '(' || c == '[' || c == '{') && n < 8192) st[n++] = i;
        else if (c == ')' || c == ']' || c == '}') {
            char o = c == ')' ? '(' : c == ']' ? '[' : '{';
            int k = n - 1;
            while (k >= 0 && tk[st[k]].s[0] != o) k--;
            if (k >= 0) { match[st[k]] = i; match[i] = st[k]; n = k; encl[i] = n ? st[n - 1] : -1; }
        }
    }
}

static int wordc(int c) { return isalnum(c) || c == '_' || c == '$' || c >= 128; }

/* the line of every identifier token: the lines that are wholly comment are
 * blanked in a copy of the source, then the identifiers are searched in order.
 * Every identifier stands in the source in token order, so the search cannot run
 * past its token; a word in a trailing comment or a string can only make a line
 * number EARLY. */
static void lines_of(const char *src) {
    char *b = strdup(src);
    int in = 0;
    for (char *p = b; *p;) {
        char *e = strchr(p, '\n'); if (!e) e = p + strlen(p);
        char *t = p;
        while (t < e && (*t == ' ' || *t == '\t')) t++;
        char *stop = NULL;
        if (in || (t + 1 < e && t[0] == '/' && t[1] == '*')) {
            char *c = strstr(in ? t : t + 2, "*/");
            if (c && c < e) { stop = c + 2; in = 0; } else { stop = e; in = 1; }
        } else if (t + 1 < e && t[0] == '/' && t[1] == '/') stop = e;
        if (stop) for (char *q = t; q < stop; q++) *q = ' ';
        p = *e ? e + 1 : e;
    }
    free(tline);
    tline = calloc((size_t)ntk + 1, sizeof *tline);
    char *cur = b; int line = 1;
    for (int i = 0; i < ntk; i++) {
        if (tk[i].t != 'i') continue;
        size_t n = strlen(tk[i].s);
        for (char *f = cur; (f = strstr(f, tk[i].s)); f++) {
            if ((f > b && wordc((unsigned char)f[-1])) || wordc((unsigned char)f[n])) continue;
            for (char *q = cur; q < f; q++) if (*q == '\n') line++;
            cur = f + n;
            tline[i] = line;
            break;
        }
    }
    free(b);
}

static int load(int f) {
    char *src = slurp(files[f].path, NULL);
    lex(src);
    pairs();
    lines_of(src);
    free(src);
    return ntk;
}

static void add_member(int k, const char *name, int line, const char *kind) {
    for (int i = 0; i < nmem; i++) if (mem[i].svc == k && !strcmp(mem[i].name, name)) return;
    if (nmem == MM) { fprintf(stderr, "too many members\n"); exit(2); }
    Mem *m = &mem[nmem++];
    m->svc = k; m->line = line;
    snprintf(m->name, sizeof m->name, "%s", name);
    snprintf(m->kind, sizeof m->kind, "%s", kind);
}

/* token index of `interface NAME`, or -1 */
static int find_iface(const char *name) {
    for (int i = 0; i + 1 < ntk; i++) if (is(i, "interface") && is(i + 1, name)) return i;
    return -1;
}

static void members_of(int k, int f, const char *iname, int depth) {
    if (depth > 4) return;
    load(f);
    int i = find_iface(iname);
    if (i < 0) return;
    if (!depth) { sv[k].iline = tline[i]; sv[k].file = f; }
    static char parents[8][96]; int np = 0;
    int j = i + 2, angle = 0, ext = 0;
    for (; j < ntk && !(is(j, "{") && !angle); j++) {
        if (is(j, "<")) angle++;
        else if (is(j, ">")) angle--;
        else if (is(j, "extends") && !angle) ext = 1;
        else if (ext && !angle && ident(j) && np < 8) snprintf(parents[np++], 96, "%s", tk[j].s);
    }
    if (j >= ntk || match[j] < 0) return;
    int open = j, close = match[j];
    /* the raw lines of the body that end in ';' or ')' */
    {
        int first = 0, last = 0;
        for (int t = i; t <= open; t++) if (tline[t]) first = tline[t];
        for (int t = open; t < close; t++) if (tline[t]) last = tline[t];
        char *src = slurp(files[f].path, NULL), *s = src;
        int ln = 1, lvl = 0, comm = 0;
        while (*s) {
            /* the bracket level of the body, counted on the raw text: a second
             * count, independent of the token parse */
            if (ln > first) {
                const char *e1 = strchr(s, '\n'), *last_c = NULL;
                if (!e1) e1 = s + strlen(s);
                for (const char *c = s; c < e1; c++) {
                    if (comm) { if (c[0] == '*' && c[1] == '/') { comm = 0; c++; } continue; }
                    if (c[0] == '/' && c[1] == '*') { comm = 1; c++; continue; }
                    if (c[0] == '/' && c[1] == '/') break;
                    if (strchr("([{<", *c)) lvl++;
                    else if (strchr(")]}", *c) || (*c == '>' && c > s && c[-1] != '=')) lvl--;
                    if (!isspace((unsigned char)*c)) last_c = c;
                }
                if (last_c && *last_c == ';' && lvl == 0) body_top[k]++;
            }
            char *e = strchr(s, '\n');
            size_t n = e ? (size_t)(e - s) : strlen(s);
            while (n && isspace((unsigned char)s[n - 1])) n--;
            if (ln > first) {
                const char *t = s;
                while (isspace((unsigned char)*t)) t++;
                if (*t == '}' && ln > last) break;
                body_lines[k]++;
                if (n && (s[n - 1] == ';' || s[n - 1] == ')') && !starts(t, "//") && *t != '*') body_end[k]++;
            }
            if (!e) break;
            s = e + 1; ln++;
        }
        free(src);
    }
    for (int s = open + 1; s < close;) {
        int e = s, d = 0;
        for (; e < close; e++) {
            if (tk[e].t == 's') continue;
            char c = tk[e].t == 'p' ? tk[e].s[0] : 0;
            if (c == '(' || c == '[' || c == '{' || c == '<') d++;
            else if (c == ')' || c == ']' || c == '}') d--;
            else if (c == '>' && !is(e - 1, "=")) d--;
            else if ((c == ';' || c == ',') && d <= 0) break;
        }
        int n = s;
        while (n < e && is(n, "readonly") && !is(n + 1, "(") && !is(n + 1, ":")) n++;
        if ((is(n, "get") || is(n, "set")) && ident(n + 1)) n++;
        if (n < e && (ident(n) || str(n))) {
            int a = n + 1;
            if (is(a, "?")) a++;
            const char *kind = "value";
            int ev = 0, arrow = 0;
            for (int t = a; t < e; t++) {
                if (ident(t) && ends(tk[t].s, "Event") && is(t + 1, "<")) ev = 1;
                if (is(t, "=") && is(t + 1, ">")) arrow = 1;
            }
            const char *nm = tk[n].s;
            if (is(a, "(") || is(a, "<")) kind = "method";
            else if (is(a, ":") && (is(a + 1, "(") || is(a + 1, "<")) && arrow) kind = "method";
            if ((starts(nm, "on") && isupper((unsigned char)nm[2])) || (is(a, ":") && ev)) kind = "event";
            int line = tline[n];
            add_member(k, nm, line, kind);
        }
        s = e + 1;
    }
    /* parents after the own body: members_of lexes anew */
    char mine[8][96]; int nm = np;
    memcpy(mine, parents, sizeof mine);
    for (int p = 0; p < nm; p++) {
        int t = -1;
        for (int q = 0; q < syms[f].ni; q++) if (!strcmp(syms[f].i[q].local, mine[p])) {
            int hops[64], nh = 0; Found r;
            if (find_name(syms[f].i[q].target, syms[f].i[q].name, 0, hops, &nh, &r)) { t = r.file; snprintf(mine[p], 96, "%s", syms[f].i[q].name); }
        }
        members_of(k, t < 0 ? f : t, mine[p], depth + 1);
    }
}

/* ---- uses ---- */
typedef struct { char name[96]; int field; } Hold;

static int is_field_hook(const char *n, const char *field) {
    /* case is ignored (useZCodeAgentService / zcodeAgentService). A use<Field>View
     * hook TAKES a service and returns a view object, so it is not a holder. */
    return starts(n, "use") && !strcasecmp(n + 3, field);
}

static void hold_add(Hold *h, int *n, const char *name) {
    if (!islower((unsigned char)name[0]) && name[0] != '_') return;
    static const char *NOT[] = { "null", "undefined", "this", "services", "await", "new", "typeof" };
    for (int i = 0; i < 7; i++) if (!strcmp(name, NOT[i])) return;
    for (int i = 0; i < *n; i++) if (!strcmp(h[i].name, name)) return;
    if (*n < 32) { snprintf(h[*n].name, 96, "%s", name); h[*n].field = 0; (*n)++; }
}

/* start of the chain a.b?.c that ends at token i */
static int chain_start(int i) {
    for (;;) {
        if (!is(i - 1, ".")) return i;
        int j = i - 2;
        if (is(j, "?") || is(j, "!")) j--;
        if (is(j, ")") && match[j] >= 0) j = match[j] - 1;
        if (!ident(j)) return i;
        i = j;
    }
}

/* per file and service */
typedef struct { char name[96]; int line; } Got;
static Got got[512]; static int ngot;
static void got_add(const char *name, int line) {
    for (int i = 0; i < ngot; i++) if (!strcmp(got[i].name, name)) return;
    if (ngot < 512) { snprintf(got[ngot].name, 96, "%s", name); got[ngot].line = line; ngot++; }
}

/* returns 1 when the service is handed on as a whole */
static int scan_use(int k, int *bare, int *wline) {
    Hold h[32]; int nh = 0;
    const char *field = sv[k].field;
    int has = strcmp(field, "-") != 0;
    if (has) { snprintf(h[0].name, 96, "%s", field); h[0].field = 1; nh = 1; }
    /* names annotated with the contract: declarations, not assignments */
    for (int i = 0; i < ntk; i++) {
        if (!ident(i) || strcmp(tk[i].s, sv[k].name)) continue;
        int j = i - 1;
        if (is(j, "<") && is(j - 1, "Pick")) j -= 2;
        if (is(j, ":")) {
            int v = j - 1;
            if (is(v, "?")) v--;
            if (ident(v)) hold_add(h, &nh, tk[v].s);
        }
    }
    /* one assignment from any of those */
    int typed = nh;
    for (int i = 0; i < ntk; i++) {
        if (!ident(i)) continue;
        int isf = has && !strcmp(tk[i].s, field), hook = has && is_field_hook(tk[i].s, field), held = 0;
        for (int q = 0; q < typed; q++) if (!strcmp(tk[i].s, h[q].name)) held = 1;
        if (!isf && !hook && !held) continue;
        int after = i + 1;
        if (hook && is(after, "(") && match[after] >= 0) after = match[after] + 1;
        int s = chain_start(i);
        if (is(s - 1, "=") && ident(s - 2) && (is(s - 3, "const") || is(s - 3, "let"))
            && (is(after, ";") || (is(after, "?") && is(after + 1, "?")) || (is(after, "|") && is(after + 1, "|"))))
            hold_add(h, &nh, tk[s - 2].s);
        if (isf && is(i + 1, ":") && ident(i + 2) && (is(i + 3, ",") || is(i + 3, "}")))
            hold_add(h, &nh, tk[i + 2].s);
    }
    int whole = 0;
    for (int i = 0; i < ntk; i++) {
        if (!ident(i)) continue;
        int w = -1;
        for (int q = 0; q < nh; q++) if (!strcmp(tk[i].s, h[q].name)) { w = q; break; }
        int hook = has && is_field_hook(tk[i].s, field);
        if (w < 0 && !hook) continue;
        if (!hook && !h[w].field && is(i - 1, ".") && !is(i - 2, ".")) continue;   /* another object's property */
        if (is(i - 1, "function")) continue;
        int j = i + 1;
        if (hook) {
            if (!is(j, "(") || match[j] < 0) continue;
            j = match[j] + 1;
        }
        int a = j;
        if (is(a, "!") && !is(a + 1, "=")) a++;
        if (is(a, "?") && is(a + 1, ".")) a++;
        if (is(a, ".") && !is(a + 1, ".")) {
            if (ident(a + 1)) { got_add(tk[a + 1].s, tline[a + 1]); continue; }
            if (is(a + 1, "[") && str(a + 2)) { got_add(tk[a + 2].s, tline[i]); continue; }
        }
        if (is(a, "[") && str(a + 1) && is(a + 2, "]")) { got_add(tk[a + 1].s, tline[i]); continue; }
        /* declarations, keys, assignments to the name */
        if (is(j, ":") && !is(i - 1, "?")) continue;
        if (is(j, "?") && is(j + 1, ":")) continue;
        if (is(j, "=") && !is(j + 1, "=")) continue;
        int s = chain_start(i);
        /* truth tests and comparisons */
        if (is(s - 1, "!") || is(s - 1, "typeof")) continue;
        if ((is(j, "&") && is(j + 1, "&")) || (is(j, "?") && !is(j + 1, "?"))) continue;
        if ((is(j, "=") || is(j, "!")) && is(j + 1, "=")) continue;
        if (is(s - 1, "(") && is(s - 2, "if") && is(j, ")")) continue;
        /* const { a, b } = holder */
        if (is(s - 1, "=") && is(s - 2, "}") && match[s - 2] >= 0 && (is(j, ";") || is(j, ")") || is(j, ","))) {
            int o = match[s - 2];
            for (int t = o + 1; t < s - 2; t++)
                if (ident(t) && encl[t] == o && (is(t - 1, "{") || is(t - 1, ","))) got_add(tk[t].s, tline[t]);
            continue;
        }
        /* an alias assignment already followed */
        if (is(s - 1, "=") && ident(s - 2) && (is(s - 3, "const") || is(s - 3, "let")) && (is(j, ";") || is(j, "?") || is(j, "|"))) continue;
        int o = encl[i];
        if (o >= 0 && match[o] >= 0) {
            int c = match[o];
            if (is(o, "{")) {
                /* a binding: } = x, ({ a }: T), ({ a }) => */
                if ((is(c + 1, "=") && !is(c + 2, "=")) || is(c + 1, ":") || is(c + 1, "from")) continue;
                if (is(c + 1, ")") && is(c + 2, "=") && is(c + 3, ">")) continue;
                /* the declaration of a function whose parameter is destructured */
                if (is(c + 1, ")") && is(c + 2, "{")) continue;
            }
            /* hook dependencies: , [ a, b ]) */
            if (is(o, "[") && is(o - 1, ",") && (is(c + 1, ")") || (is(c + 1, ",") && is(c + 2, ")")))) continue;
        }
        if (is(s - 1, "{") && is(s - 2, "import")) continue;
        whole = 1;
        if (!*wline) *wline = tline[i];
    }
    *bare = 0;
    if (!ngot && !whole) {
        for (int i = 0; i < ntk; i++) {
            if (!ident(i)) continue;
            for (int q = 0; q < nh; q++) if (!strcmp(tk[i].s, h[q].name)) *bare = 1;
        }
    }
    return whole;
}

static int area_id(const char *a) {
    for (int i = 0; i < nareas; i++) if (!strcmp(areas[i], a)) return i;
    if (nareas == MA) { fprintf(stderr, "too many areas\n"); exit(2); }
    snprintf(areas[nareas], 32, "%s", a);
    return nareas++;
}

static void area_list(FILE *f, const long *a) {
    int any = 0;
    for (int i = 0; i < nareas; i++) if (a[i]) { fprintf(f, "%s%s:%ld", any ? "," : "", areas[i], a[i]); any = 1; }
    if (!any) fputc('-', f);
}

int main(int argc, char **argv) {
    if (argc != 7) { fprintf(stderr, "usage: ROOT PKG_JQ LEDGER NAMES USE OUT_DIR\n"); return 2; }
    root = argv[1];
    const char *out = argv[6];
    excluded_f = out_open(out, "needs-excluded.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    load_packages(argv[2]);
    load_ledger(argv[3]);
    banned_init();
    syms = calloc((size_t)nfiles, sizeof *syms);
    unres = out_open(out, "needs-unres.tsv");
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    fclose(unres);

    static char line[8192];
    FILE *g = fopen(argv[4], "r");
    if (!g) { perror(argv[4]); return 2; }
    for (int first = 1; fgets(line, sizeof line, g); first = 0) {
        if (first || nsv == MS) continue;
        line[strcspn(line, "\n")] = 0;
        char *a = strchr(line, '\t');
        if (!a) continue;
        *a++ = 0;
        char *b = strchr(a, '\t');
        if (b) *b = 0;
        snprintf(sv[nsv].name, 96, "%s", line);
        snprintf(sv[nsv].field, 96, "%s", a);
        sv[nsv].file = -1;
        nsv++;
    }
    fclose(g);

    for (int k = 0; k < nsv; k++) {
        for (int f = 0; f < nfiles; f++) {
            if (!starts(files[f].path, SRC) || strcmp(kind_of(files[f].path), "source")) continue;
            int has = 0;
            for (int d = 0; d < syms[f].nd; d++) if (!strcmp(syms[f].d[d].name, sv[k].name) && syms[f].d[d].type) has = 1;
            for (int x = 0; x < syms[f].nx; x++) if (syms[f].x[x].target < 0 && !strcmp(syms[f].x[x].name, sv[k].name)) has = 1;
            if (!has) continue;
            load(f);
            if (find_iface(sv[k].name) < 0) continue;
            members_of(k, f, sv[k].name, 0);
            break;
        }
        if (sv[k].file >= 0) continue;
        /* a second descriptor of another contract: const NAME = createServiceDescriptor<T> */
        for (int f = 0; f < nfiles && sv[k].file < 0; f++) {
            if (!starts(files[f].path, SRC) || strcmp(kind_of(files[f].path), "source")) continue;
            int has = 0;
            for (int x = 0; x < syms[f].nx; x++) if (syms[f].x[x].target < 0 && !strcmp(syms[f].x[x].name, sv[k].name)) has = 1;
            if (!has) continue;
            load(f);
            char t[96] = "";
            for (int i = 0; i + 4 < ntk; i++)
                if (is(i, sv[k].name) && is(i + 1, "=") && is(i + 2, "createServiceDescriptor") && is(i + 3, "<")) snprintf(t, sizeof t, "%s", tk[i + 4].s);
            for (int q = 0; *t && q < syms[f].ni; q++) if (!strcmp(syms[f].i[q].local, t)) {
                int hops[64], nh = 0; Found r;
                if (find_name(syms[f].i[q].target, syms[f].i[q].name, 0, hops, &nh, &r)) {
                    fprintf(stderr, "alias: %s takes the members of %s\n", sv[k].name, t);
                    members_of(k, r.file, t, 0);
                }
            }
        }
        if (sv[k].file < 0) fprintf(stderr, "no interface for %s\n", sv[k].name);
    }

    g = fopen(argv[5], "r");
    if (!g) { perror(argv[5]); return 2; }
    FILE *mu = out_open(out, "service-member-use.tsv");
    fprintf(mu, "area\tclass\tfile\tline\tservice\tmember\tin_contract\n");
    static char cur[PATHN];
    for (int first = 1; fgets(line, sizeof line, g); first = 0) {
        if (first) continue;
        line[strcspn(line, "\n")] = 0;
        char *c[6] = { 0 }, *s = line;
        for (int i = 0; i < 6 && s; i++) { c[i] = s; s = strchr(s, '\t'); if (s) *s++ = 0; }
        if (!c[3]) continue;
        int k;
        for (k = 0; k < nsv; k++) if (!strcmp(sv[k].name, c[3])) break;
        int f = find_file(c[2]);
        if (k == nsv || f < 0) { fprintf(stderr, "unknown use %s %s\n", c[2], c[3]); continue; }
        if (strcmp(cur, c[2])) { load(f); snprintf(cur, sizeof cur, "%s", c[2]); }
        int ui = starts(c[2], "packages/ui/"), screen = !strcmp(c[1], "SCREEN"), ar = area_id(c[0]);
        ngot = 0;
        int bare = 0, wline = 0, whole = scan_use(k, &bare, &wline);
        Sum *t = &sum[k];
        t->uses++;
        int told = 0;
        for (int q = 0; q < ngot; q++) {
            int m;
            for (m = 0; m < nmem; m++) if (mem[m].svc == k && !strcmp(mem[m].name, got[q].name)) break;
            fprintf(mu, "%s\t%s\t%s\t%d\t%s\t%s\t%s\n", c[0], c[1], c[2], got[q].line, sv[k].name, got[q].name, m < nmem ? "yes" : "NO");
            if (m == nmem) { t->notmember++; continue; }
            told = 1;
            mem[m].gui++; mem[m].ui += ui; mem[m].screen += screen; mem[m].area[ar]++;
        }
        if (whole) {
            fprintf(mu, "%s\t%s\t%s\t%d\t%s\t(WHOLE)\t-\n", c[0], c[1], c[2], wline, sv[k].name);
            t->whole_ui += ui; t->whole_screen += screen; t->warea[ar]++;
        }
        if (told && whole) t->told_whole++;
        else if (told) t->told++;
        else if (whole) t->whole_only++;
        else if (bare) t->bare++;
        else t->typeonly++;
    }
    fclose(g);
    fclose(mu);

    FILE *o = out_open(out, "service-methods.tsv");
    fprintf(o, "service\tmember\tline\tkind\tgui_files\tui_files\tscreen_files\tareas\tcontract_file\n");
    for (int k = 0; k < nsv; k++) {
        const char *cf = sv[k].file < 0 ? "-" : files[sv[k].file].path;
        for (int m = 0; m < nmem; m++) {
            if (mem[m].svc != k) continue;
            fprintf(o, "%s\t%s\t%d\t%s\t%ld\t%ld\t%ld\t", sv[k].name, mem[m].name, mem[m].line, mem[m].kind, mem[m].gui, mem[m].ui, mem[m].screen);
            area_list(o, mem[m].area);
            fprintf(o, "\t%s\n", cf);
        }
        long w = sum[k].told_whole + sum[k].whole_only;
        fprintf(o, "%s\t(WHOLE)\t0\t-\t%ld\t%ld\t%ld\t", sv[k].name, w, sum[k].whole_ui, sum[k].whole_screen);
        area_list(o, sum[k].warea);
        fprintf(o, "\t%s\n", cf);
    }
    fclose(o);

    FILE *p = out_open(out, "service-methods-sum.tsv");
    fprintf(p, "service\tmembers\tused_gui\tused_ui\tused_screen\tunused_gui\tbody_lines_ending\tuses\tmembers_only\tmembers_and_whole\twhole_only\ttype_only\tname_but_nothing\taccess_not_in_contract\tbody_top_level_lines_semicolon\n");
    long T[14] = { 0 };
    for (int k = 0; k < nsv; k++) {
        long n = 0, ug = 0, uu = 0, us = 0;
        for (int m = 0; m < nmem; m++) if (mem[m].svc == k) { n++; ug += mem[m].gui > 0; uu += mem[m].ui > 0; us += mem[m].screen > 0; }
        Sum *t = &sum[k];
        long v[14] = { n, ug, uu, us, n - ug, body_end[k], t->uses, t->told, t->told_whole, t->whole_only, t->typeonly, t->bare, t->notmember, body_top[k] };
        fprintf(p, "%s", sv[k].name);
        for (int i = 0; i < 14; i++) { fprintf(p, "\t%ld", v[i]); T[i] += v[i]; }
        fputc('\n', p);
    }
    fclose(p);
    printf("services %d, members %ld, used by a GUI file %ld, by a ui file %ld, by a screen %ld, unused %ld\n", nsv, T[0], T[1], T[2], T[3], T[4]);
    printf("interface body lines ending in ; or ) : %ld (members found %ld); of them at the top level of a body ending in ; : %ld\n", T[5], T[0], T[13]);
    for (int k = 0; k < nsv; k++) {
        long n = 0;
        for (int m = 0; m < nmem; m++) n += mem[m].svc == k;
        if (n != body_top[k]) printf("differs\t%s\tmembers %ld\ttop-level lines %ld\n", sv[k].name, n, body_top[k]);
    }
    printf("uses %ld: members only %ld, members and whole %ld, whole only %ld, type only %ld, name but nothing %ld; accesses not in the contract %ld\n", T[6], T[7], T[8], T[9], T[10], T[11], T[12]);
    return 0;
}
