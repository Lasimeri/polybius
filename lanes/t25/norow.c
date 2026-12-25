/* Run 6, deliverable 1: the files of the original in no ledger row that the
 * services or the logic of the graphical interface wait on, name by name.
 *   tcc -Wall -Werror -run norow.c ROOT PKG_JQ LEDGER QUEUE_TSV LOGIC_OUTSIDE LANE_DIR
 * files.c (resolver, import scan by name, re-export walk) is included.
 * SETS (a): the files of column waits_no_row of the queue, importers = the queue
 * rows that list them. (b): the targets marked no-row in logic-graph-outside.tsv,
 * importers = the LOGIC files that list them.
 * NAMES: an import or re-export of an importer counts for a file T when its
 * specifier resolves to T or the re-export walk of the name ends in T. A
 * namespace import `* as x` counts each member x.NAME the importer writes.
 * KIND, assigned by rule, first match:
 *   TYPES-ONLY  no `source` file of the whole tree reaches T with a value import
 *               or value re-export (every one is `import type`, `export type`, an
 *               inline `type`, a name declared type/interface and no value, or
 *               import("x") in a type position), and at least one reaches it
 *   CHANNEL     a code token of T (not a comment, not a string) is one of
 *               CHANNEL_WORDS: it exists to carry a call between two processes
 *   FEATURE     the rest
 * PATH WORD: the census ban rule on the path (vendor), else the catalogue's R05
 * account words on the path in lower case.
 * Writes norow-use.tsv, norow-files.tsv, proposed-rows-norow.tsv,
 * norow-channel.tsv, norow-check.tsv (the files to Read) and two scratch files.
 * Reads norow-judged.tsv if present: path, verdict, evidence, replacement. */
#define main files_main
#include "files.c"
#undef main

static const char *CHANNEL_WORDS[] = { "ipcRenderer", "ipcMain", "contextBridge", "MessagePort", "MessagePortMain",
    "MessageChannel", "postMessage", "IChannel", "IServerChannel", "IMessagePassingProtocol", "ChannelClient",
    "ChannelServer", "ProxyChannel", "WebSocket" };
#define NCW (sizeof CHANNEL_WORDS / sizeof *CHANNEL_WORDS)
static const char *ACCOUNT[] = { "rewards", "highspeed", "offpeak", "off-peak", "marketing", "cloud-content", "cloudcontent",
    "/feedback/", "web-remote", "webremote", "conversationshare", "codingplan", "coding-plan", "startplan", "start-plan",
    "quota", "manual-claim-plan", "billing", "subscription" };

#define NT 160
typedef struct {
    int f;                     /* file index */
    unsigned char *a, *b;      /* importer sets, by file index */
    int na, nb, tree_value, tree_type;
    long lines;
    const char *kind, *chan;
    char verdict[64], repl[600];
} T_;
static T_ T[NT]; static int nT;

typedef struct { int t; char name[120]; int av, at, bv, bt; } N_;
static N_ *N; static int nN, cN;

typedef struct { char name[120]; int value; } Hit;
static Hit *H; static int nH, cH;

static void hit(const char *name, int value) {
    for (int i = 0; i < nH; i++) if (!strcmp(H[i].name, name)) { H[i].value |= value; return; }
    GROW(H, nH, cH);
    snprintf(H[nH].name, sizeof H[nH].name, "%s", name);
    H[nH++].value = value;
}
static int type_only_decl(int f, const char *name) {
    int ty = 0;
    for (int i = 0; i < syms[f].nd; i++) if (!strcmp(syms[f].d[i].name, name)) { if (!syms[f].d[i].type) return 0; ty = 1; }
    return ty;
}
static int walk_name(int d, const char *name, Found *r) {
    int hops[64], nh = 0;
    return find_name(d, name, 0, hops, &nh, r);
}
/* every name file P takes from file t */
static void hits(int P, int t) {
    nH = 0;
    for (int k = 0; k < syms[P].ni; k++) {
        Imp *m = &syms[P].i[k];
        int d = m->target;
        if (d < 0) continue;
        if (!strcmp(m->name, "*")) {
            if (d != t) continue;
            if (*m->local) {
                char *src = slurp(files[P].path, NULL);
                lex(src);
                free(src);
                int got = 0;
                for (int i = 0; i + 2 < ntk; i++)
                    if (tk[i].t == 'i' && !strcmp(tk[i].s, m->local) && is(i + 1, ".") && ident(i + 2) && !is(i - 1, ".")) {
                        hit(tk[i + 2].s, !m->type && !type_only_decl(t, tk[i + 2].s));
                        got = 1;
                    }
                if (!got) hit("*", !m->type);
            } else hit("(dynamic import)", !m->type && !dyn_type_only(P, t));
        } else if (!*m->name) {
            if (d == t) hit("(side effect)", 1);
        } else {
            Found r;
            int ok = walk_name(d, m->name, &r);
            int f = ok ? r.file : d;
            if (d == t || f == t) hit(m->name, !(m->type || (ok && r.type) || type_only_decl(f, m->name)));
        }
    }
    for (int k = 0; k < syms[P].nx; k++) {
        Xp *x = &syms[P].x[k];
        int d = x->target;
        if (d < 0) continue;
        if (!x->orig) { if (d == t) hit("(export *)", !x->type); continue; }
        Found r;
        int ok = walk_name(d, x->orig, &r);
        int f = ok ? r.file : d;
        if (d == t || f == t) hit(x->orig, !(x->type || (ok && r.type) || type_only_decl(f, x->orig)));
    }
}

static int target_of(const char *path) {
    int f = find_file(path);
    if (f < 0) return -1;
    for (int i = 0; i < nT; i++) if (T[i].f == f) return i;
    if (nT == NT) exit(2);
    T[nT].f = f;
    T[nT].a = calloc((size_t)nfiles, 1);
    T[nT].b = calloc((size_t)nfiles, 1);
    snprintf(T[nT].verdict, sizeof T[nT].verdict, "-");
    return nT++;
}
static int split(char *line, char **f, int max) {
    int n = 0;
    line[strcspn(line, "\n")] = 0;
    for (char *s = line; s && n < max;) { f[n++] = s; s = strchr(s, '\t'); if (s) *s++ = 0; }
    return n;
}
static int by_path(const void *a, const void *b) { return strcmp(files[((const T_ *)a)->f].path, files[((const T_ *)b)->f].path); }
static int by_name(const void *a, const void *b) {
    const N_ *x = a, *y = b;
    if (x->t != y->t) return x->t - y->t;
    int cx = x->av + x->at + x->bv + x->bt, cy = y->av + y->at + y->bv + y->bt;
    return cx != cy ? cy - cx : strcmp(x->name, y->name);
}
static int cmpstr(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }
static const char *path_word(const char *p) {
    static char low[PATHN];
    if (path_banned(p)) return "vendor";
    size_t i = 0;
    for (; p[i] && i < sizeof low - 1; i++) low[i] = (char)tolower((unsigned char)p[i]);
    low[i] = 0;
    for (size_t k = 0; k < sizeof ACCOUNT / sizeof *ACCOUNT; k++) if (strstr(low, ACCOUNT[k])) return ACCOUNT[k];
    return "-";
}
static void join(char *out, size_t cap, char **v, int n, int max) {
    size_t u = 0;
    out[0] = 0;
    qsort(v, (size_t)n, sizeof *v, cmpstr);
    int shown = 0, uniq = 0;
    for (int i = 0; i < n; i++) {
        if (i && !strcmp(v[i], v[i - 1])) continue;
        uniq++;
        if (shown < max && u + strlen(v[i]) + 3 < cap) { u += (size_t)snprintf(out + u, cap - u, "%s%s", u ? "; " : "", v[i]); shown++; }
    }
    if (uniq > shown) snprintf(out + u, cap - u, "; (+%d more)", uniq - shown);
    if (!n) snprintf(out, cap, "-");
}

int main(int argc, char **argv) {
    if (argc != 7) { fprintf(stderr, "usage: ROOT PKG_JQ LEDGER QUEUE_TSV LOGIC_OUTSIDE LANE_DIR\n"); return 2; }
    root = argv[1];
    const char *out = argv[6];
    excluded_f = out_open(out, "norow-scratch-excluded.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    load_packages(argv[2]);
    load_ledger(argv[3]);
    banned_init();
    syms = calloc((size_t)nfiles, sizeof *syms);
    unres = out_open(out, "norow-scratch-unresolved.tsv");
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    fclose(unres);

    static char line[65536];
    char *f[64];
    int missing = 0;
    FILE *q = fopen(argv[4], "r");
    if (!q) { perror(argv[4]); return 2; }
    for (int row = 0; fgets(line, sizeof line, q); row++) {
        if (!row || split(line, f, 64) < 18 || !*f[14]) continue;
        int p = find_file(f[2]);
        if (p < 0) { printf("NOT FOUND importer %s\n", f[2]); continue; }
        for (char *s = f[14]; s && *s;) {
            char *e = strstr(s, "; ");
            if (e) { *e = 0; e += 2; }
            int t = target_of(s);
            if (t < 0) { printf("NOT FOUND (a) %s\n", s); missing++; } else T[t].a[p] = 1;
            s = e;
        }
    }
    fclose(q);
    q = fopen(argv[5], "r");
    if (!q) { perror(argv[5]); return 2; }
    for (int row = 0; fgets(line, sizeof line, q); row++) {
        if (!row || split(line, f, 8) < 4 || strcmp(f[1], "no-row")) continue;
        int p = find_file(f[0]), t = target_of(f[3]);
        if (p < 0 || t < 0) { printf("NOT FOUND (b) %s %s\n", f[0], f[3]); missing++; continue; }
        T[t].b[p] = 1;
    }
    fclose(q);
    qsort(T, (size_t)nT, sizeof *T, by_path);

    int in_ledger = 0, na_t = 0, nb_t = 0, both = 0, noname = 0;
    for (int t = 0; t < nT; t++) {
        T_ *x = &T[t];
        in_ledger += files[x->f].ledger >= 0;
        for (int p = 0; p < nfiles; p++) {
            x->na += x->a[p];
            x->nb += x->b[p];
            if (x->a[p] || x->b[p]) {
                hits(p, x->f);
                if (!nH) { noname++; printf("NO NAME %s <- %s\n", files[x->f].path, files[p].path); }
                for (int h = 0; h < nH; h++) {
                    int k = nN - 1;
                    while (k >= 0 && !(N[k].t == t && !strcmp(N[k].name, H[h].name))) k--;
                    if (k < 0) {
                        GROW(N, nN, cN);
                        k = nN++;
                        memset(&N[k], 0, sizeof *N);
                        N[k].t = t;
                        snprintf(N[k].name, sizeof N[k].name, "%s", H[h].name);
                    }
                    if (x->a[p]) { if (H[h].value) N[k].av++; else N[k].at++; }
                    if (x->b[p]) { if (H[h].value) N[k].bv++; else N[k].bt++; }
                }
            }
            if (p != x->f && !strcmp(kind_of(files[p].path), "source")) {
                hits(p, x->f);
                int v = 0;
                for (int h = 0; h < nH; h++) v |= H[h].value;
                if (nH) { if (v) x->tree_value++; else x->tree_type++; }
            }
        }
        na_t += x->na > 0;
        nb_t += x->nb > 0;
        both += x->na > 0 && x->nb > 0;
        char *src = slurp(files[x->f].path, NULL);
        x->lines = 0;
        for (char *s = src; *s; s++) x->lines += *s == '\n';
        lex(src);
        free(src);
        x->chan = "-";
        for (int i = 0; i < ntk; i++) if (tk[i].t == 'i')
            for (size_t w = 0; w < NCW; w++) if (x->chan[0] == '-' && !strcmp(tk[i].s, CHANNEL_WORDS[w])) x->chan = CHANNEL_WORDS[w];
        x->kind = !x->tree_value && x->tree_type ? "TYPES-ONLY" : x->chan[0] != '-' ? "CHANNEL" : "FEATURE";
    }

    char jp[PATHN];
    snprintf(jp, sizeof jp, "%s/norow-judged.tsv", out);
    FILE *j = fopen(jp, "r");
    int judged = 0, wrong = 0;
    if (j) {
        for (int row = 0; fgets(line, sizeof line, j); row++) {
            if (!row || split(line, f, 4) < 4) continue;
            int w = find_file(f[0]), got = 0;
            for (int t = 0; t < nT; t++) if (T[t].f == w) {
                got = 1;
                snprintf(T[t].verdict, sizeof T[t].verdict, "%s", f[1]);
                snprintf(T[t].repl, sizeof T[t].repl, "%s", f[3]);
                if (strcmp(f[1], "-")) { judged++; wrong += strcmp(f[1], "right") != 0; }
            }
            if (!got) printf("JUDGED path not in the set %s\n", f[0]);
        }
        fclose(j);
    }

    qsort(N, (size_t)nN, sizeof *N, by_name);
    FILE *u = out_open(out, "norow-use.tsv");
    fprintf(u, "path\tkind\tname\ta_value\ta_type\tb_value\tb_type\n");
    for (int i = 0; i < nN; i++) fprintf(u, "%s\t%s\t%s\t%d\t%d\t%d\t%d\n", files[T[N[i].t].f].path, T[N[i].t].kind, N[i].name, N[i].av, N[i].at, N[i].bv, N[i].bt);
    fclose(u);

    FILE *fl = out_open(out, "norow-files.tsv"), *pr = out_open(out, "proposed-rows-norow.tsv"), *ch = out_open(out, "norow-channel.tsv");
    fprintf(fl, "path\tkind\tread_verdict\tlines\tnames\timporters_a\timporters_b\ttree_value_importers\ttree_type_only_importers\tchannel_word\tpath_word\tleaf\tno_row_direct\tno_row_reached\ttree_imports\tbare_imports\n");
    fprintf(pr, "id\tclass\tflags\tcrate\tlines\tscc\tscc_size\tlayer\twave\tlane\tstatus\tts_path\trust_path\n");
    fprintf(ch, "path\tlines\timporters_a\timporters_b\tchannel_word\tread_verdict\tin_one_process_my_reading\n");
    char *seen = malloc((size_t)nfiles);
    int *qu = malloc(sizeof *qu * (size_t)nfiles);
    for (int t = 0; t < nT; t++) {
        T_ *x = &T[t];
        File *F = &files[x->f];
        static char *v[4096], *w[4096], *b[4096];
        int nv = 0, nw = 0, nb = 0, names = 0;
        for (int i = 0; i < nN; i++) names += N[i].t == t;
        for (int k = 0; k < F->nout; k++) {
            Edge *e = &edges[F->out[k]];
            if (e->kind == 'u' || e->to == x->f) continue;
            if (nv < 4096) v[nv++] = files[e->to].path;
        }
        /* reach */
        memset(seen, 0, (size_t)nfiles);
        int head = 0, tail = 0, reached = 0;
        seen[x->f] = 1;
        qu[tail++] = x->f;
        while (head < tail) {
            int y = qu[head++];
            for (int k = 0; k < files[y].nout; k++) {
                Edge *e = &edges[files[y].out[k]];
                if (e->kind == 'u' || seen[e->to]) continue;
                seen[e->to] = 1;
                qu[tail++] = e->to;
                reached += files[e->to].ledger < 0;
            }
        }
        for (int i = 0; i < nv; i++) if (files[find_file(v[i])].ledger < 0 && nw < 4096) w[nw++] = v[i];
        /* specifiers no file of the tree answers */
        char *src = slurp(F->path, NULL);
        lex(src);
        free(src);
        for (int i = 0; i < ntk; i++) {
            if (tk[i].t != 's') continue;
            int spec = is(i - 1, "from") || is(i - 1, "import") || (is(i - 1, "(") && (is(i - 2, "import") || is(i - 2, "require")));
            const char *s = tk[i].s;
            if (!spec || !*s || strchr(s, ' ')) continue;
            int found = 0;
            for (int k = 0; k < F->nout; k++) found |= !strcmp(edges[F->out[k]].spec, s);
            if (!found && nb < 4096) b[nb++] = strdup(s);
        }
        static char S[3][2400];
        int leaf = !nv;
        join(S[0], sizeof S[0], w, nw, 8);
        join(S[1], sizeof S[1], v, nv, 8);
        join(S[2], sizeof S[2], b, nb, 12);
        fprintf(fl, "%s\t%s\t%s\t%ld\t%d\t%d\t%d\t%d\t%d\t%s\t%s\t%s\t%s\t%d\t%s\t%s\n", F->path, x->kind, x->verdict, x->lines, names, x->na, x->nb,
                x->tree_value, x->tree_type, x->chan, path_word(F->path), leaf ? "leaf" : "no", S[0], reached, S[1], S[2]);
        if (!strcmp(x->kind, "CHANNEL"))
            fprintf(ch, "%s\t%ld\t%d\t%d\t%s\t%s\t%s\n", F->path, x->lines, x->na, x->nb, x->chan, x->verdict, *x->repl ? x->repl : "NOT WRITTEN");
        else {
            char pk[PATHN];
            package_of(F->path, pk);
            const char *w0 = path_word(F->path);
            fprintf(pr, "\tPORT\t%s%s\t?%s\t%ld\t\t\t\t\t\ttodo\t%s\t?\n", !strcmp(w0, "-") ? "" : !strcmp(w0, "vendor") ? "vendor-path" : "account-path:",
                    !strcmp(w0, "-") || !strcmp(w0, "vendor") ? "" : w0, *pk ? pk : "(no package)", x->lines, F->path);
        }
    }
    fclose(fl); fclose(pr); fclose(ch);

    FILE *c = out_open(out, "norow-check.tsv");
    fprintf(c, "why\tpath\tkind\tlines\timporters\n");
    static int rest[NT]; int nr = 0, big = 0;
    for (int t = 0; t < nT; t++) {
        int n = 0;
        for (int p = 0; p < nfiles; p++) n += T[t].a[p] || T[t].b[p];
        if (n > 10) { fprintf(c, "over10\t%s\t%s\t%ld\t%d\n", files[T[t].f].path, T[t].kind, T[t].lines, n); big++; }
        else rest[nr++] = t;
    }
    for (int i = 0; i < 6 && nr >= 6; i++) {
        int t = rest[i * nr / 6], n = 0;
        for (int p = 0; p < nfiles; p++) n += T[t].a[p] || T[t].b[p];
        fprintf(c, "sixth\t%s\t%s\t%ld\t%d\n", files[T[t].f].path, T[t].kind, T[t].lines, n);
    }
    fclose(c);

    printf("files of no row: %d (a %d, b %d, both %d), in the ledger after all %d, not found %d, pairs without a name %d, name rows %d\n", nT, na_t, nb_t, both, in_ledger, missing, noname, nN);
    static const char *K[] = { "TYPES-ONLY", "CHANNEL", "FEATURE" };
    for (int k = 0; k < 3; k++) {
        int n = 0, leaf = 0; long l = 0;
        for (int t = 0; t < nT; t++) if (!strcmp(T[t].kind, K[k])) { n++; l += T[t].lines; int e = 0; for (int i = 0; i < files[T[t].f].nout; i++) e += edges[files[T[t].f].out[i]].kind != 'u'; leaf += !e; }
        printf("%s: %d files, %ld lines, %d leaves\n", K[k], n, l, leaf);
    }
    printf("over 10 importers %d; judged %d, wrong %d\n", big, judged, wrong);
    return 0;
}
