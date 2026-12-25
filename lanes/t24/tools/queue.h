/* The port queue of the services and what they use of the outside modules
 * (lane t24, run 5). Included by sheets.c after nodes; needs its types. */

/* per file, filled while the sheets are written */
typedef struct { Deps D; World W; int cases, exports, done; } PF;
static PF *pf;

/* lanes/t25: the FILE layer of each service file and the imports between them */
typedef struct { int layer, comp, comp_size, in_svc, importers; int *dep; int n, c; } SF;
static SF *sf;
static int cut_tabs(char *s, char **c, int max) {
    int n = 0;
    s[strcspn(s, "\r\n")] = 0;
    while (s && n < max) { c[n++] = s; char *t = strchr(s, '\t'); if (t) *t++ = 0; s = t; }
    for (int i = n; i < max; i++) c[i] = "";
    return n;
}
static void load_service_files(const char *files_tsv, const char *edges_tsv) {
    static char line[65536];
    char *c[13];
    sf = calloc((size_t)nfiles, sizeof *sf);
    FILE *f = fopen(files_tsv, "r");
    if (!f) { perror(files_tsv); exit(2); }
    for (int first = 1; fgets(line, sizeof line, f); first = 0) {
        if (first) continue;
        cut_tabs(line, c, 13);
        int x = find_file(c[1]);
        if (x < 0) { fprintf(stderr, "service-files: no file %s\n", c[1]); exit(2); }
        sf[x].in_svc = 1; sf[x].comp = atoi(c[3]); sf[x].comp_size = atoi(c[4]); sf[x].layer = atoi(c[5]);
    }
    fclose(f);
    f = fopen(edges_tsv, "r");
    if (!f) { perror(edges_tsv); exit(2); }
    for (int first = 1; fgets(line, sizeof line, f); first = 0) {
        if (first) continue;
        cut_tabs(line, c, 13);
        int a = find_file(c[0]), b = find_file(c[1]);
        if (a < 0 || b < 0) { fprintf(stderr, "service-file-edges: no file %s %s\n", c[0], c[1]); exit(2); }
        if (a == b) continue;
        int k;
        for (k = 0; k < sf[a].n; k++) if (sf[a].dep[k] == b) break;
        if (k < sf[a].n) continue;
        GROW(sf[a].dep, sf[a].n, sf[a].c);
        sf[a].dep[sf[a].n++] = b; sf[b].importers++;
    }
    fclose(f);
}
/* file layer, then importers (most first), then path */
static int cmpqueue(const void *a, const void *b) {
    int x = *(const int *)a, y = *(const int *)b;
    if (sf[x].layer != sf[y].layer) return sf[x].layer - sf[y].layer;
    if (sf[x].importers != sf[y].importers) return sf[y].importers - sf[x].importers;
    return strcmp(files[x].path, files[y].path);
}
static int partner(int f) {
    for (int i = 0; i < nfiles; i++) if (i != f && sf[i].in_svc && sf[i].comp == sf[f].comp) return i;
    return -1;
}
static int blocks_outside(const Map *m) { return !m || !strcmp(m->verdict, "NONE FOUND") || !strcmp(m->verdict, "PARTLY"); }
static const char *ledger_state(int f) { return rust_state(rows[files[f].ledger].f[12]); }
static int is_svc_row(int f) { return files[f].ledger >= 0 && !strcmp(rows[files[f].ledger].f[3], "zc-services"); }

/* ---- what the service files use of the outside modules ---- */
typedef struct { const char *mod, *orig; char *chain; int how; int file, line; } Use;
enum { U_CALL, U_NEW, U_REF, U_EXTENDS, U_TYPE, U_REEXPORT, U_IMPORTED, U_N };
static const char *UNAME[U_N] = { "call", "new", "ref", "extends", "type", "re-export", "import only" };
static Use *uses; static int nuses, cuses;
static void add_use(const char *mod, const char *orig, const char *chain, int how, int file, int line) {
    GROW(uses, nuses, cuses);
    Use *u = &uses[nuses++];
    u->mod = strdup(mod); u->orig = strdup(orig); u->chain = strdup(chain); u->how = how; u->file = file; u->line = line;
}
/* token after the parenthesis that closes the one at j */
static int after_paren(int j) {
    int d = 0;
    for (; j < ntk; j++) { if (is(j, "(")) d++; else if (is(j, ")") && !--d) return j + 1; }
    return ntk;
}
/* extend chain by .member from token j; returns the token after it */
static int member_chain(int j, char *chain, size_t cap) {
    for (;;) {
        if (is(j, "!") && is(j + 1, ".")) j++;
        int q = is(j, "?") && is(j + 1, ".") ? j + 1 : j;
        if (!is(q, ".") || !ident(q + 1)) return j;
        size_t u = strlen(chain);
        snprintf(chain + u, cap - u, ".%.60s", tk[q + 1].s);
        j = q + 2;
    }
}
static int how_at(int start, int end) {
    int j = end;
    if (is(j, "!")) j++;
    if (is(j, "?") && is(j + 1, ".")) j += 2;
    if (is(j, "<")) { int d = 0, lim = j + 80; for (; j < ntk && j < lim; j++) { if (is(j, "<")) d++; else if (is(j, ">") && !is(j - 1, "=") && !--d) { j++; break; } } }
    if (is(start - 1, "new")) return U_NEW;
    if (is(start - 1, "extends")) return U_EXTENDS;
    if (is(start - 1, "typeof")) return U_TYPE;
    if (is(j, "(")) return U_CALL;
    return U_REF;
}
/* Local bindings of the same name hide an import: their tokens are not uses of it.
 * Rules (tokens): parameters of an arrow or of a function or method, over its body; a
 * const or let declaration, over its block. */
static int nshadowed;
static int closer(int j) { /* the bracket that closes the one at j */
    int d = 0;
    for (; j < ntk; j++) { if (opens(j)) d++; else if (closes(j) && !--d) return j; }
    return ntk - 1;
}
static int param_in(int lp, int rp, const char *name) {
    int d = 0;
    for (int q = lp; q < rp; q++) {
        if (opens(q)) d++;
        else if (closes(q)) d--;
        else if (d == 1 && ident(q) && !strcmp(tk[q].s, name) && (is(q - 1, "(") || is(q - 1, ","))) return 1;
    }
    return 0;
}
static void hide(char *h, int a, int b) { for (int q = a; q <= b && q < ntk; q++) h[q] = 1; }
static void shadow_mask(const char *name, char *h) {
    for (int i = 0; i < ntk; i++) {
        if (is(i, "=") && is(i + 1, ">")) {
            int hit = ident(i - 1) && !strcmp(tk[i - 1].s, name), lo = i - 1;
            if (is(i - 1, ")")) {
                int d = 0, b = i - 1;
                for (; b >= 0; b--) { if (is(b, ")")) d++; else if (is(b, "(") && !--d) break; }
                if (b >= 0 && param_in(b, i, name)) { hit = 1; lo = b; }
            }
            if (!hit) continue;
            int j = i + 2, end = j;
            if (is(j, "{")) end = closer(j);
            else for (int d = 0; end < ntk; end++) {
                if (opens(end)) d++;
                else if (closes(end)) { if (!d) break; d--; }
                else if (!d && (is(end, ",") || is(end, ";"))) break;
            }
            hide(h, lo, end);
        } else if (is(i, "(") && ident(i - 1) && !is(i - 1, "if") && !is(i - 1, "while") && !is(i - 1, "for") && !is(i - 1, "switch")) {
            int r = closer(i), b = r + 1;
            if (is(b, ":")) for (int d = 0; b < ntk; b++) { if (is(b, "{") && !d && !is(b - 1, ":")) break; if (is(b, "<") || is(b, "(")) d++; else if (is(b, ">") || is(b, ")")) d--; else if (!d && is(b, ";")) break; }
            if (is(b, "{") && param_in(i, r, name)) hide(h, i, closer(b));
        } else if ((is(i, "const") || is(i, "let")) && ident(i + 1) && !strcmp(tk[i + 1].s, name)) {
            int d = 0, b = i - 1, e = i;
            for (; b >= 0; b--) { if (is(b, "}")) d++; else if (is(b, "{")) { if (!d) break; d--; } }
            if (b < 0) continue;
            e = closer(b);
            hide(h, b, e);
        }
    }
}
/* needs the tokens of f loaded and o, mask from outside_of */
static void uses_of(int f, Outside *o, char *mask) {
    char mod[PATHN], chain[512];
    /* bindings made by require("m") and await import("m"), and members taken on the spot */
    for (int i = 0; i + 2 < ntk; i++) {
        if (!(is(i, "require") || is(i, "import")) || !is(i + 1, "(") || !str(i + 2) || !external_name(tk[i + 2].s, mod, sizeof mod)) continue;
        int type = is(i - 1, "typeof"), s = i - 1;
        while (is(s, "await") || is(s, "(")) s--;
        int bound = 0;
        if (is(s, "=") && is(s - 1, "}")) {
            int d = 0, b = s - 1;
            for (; b >= 0; b--) { if (is(b, "}")) d++; else if (is(b, "{") && !--d) break; }
            static Item it[4096];
            int n; braces(b, it, &n, 4096);
            for (int k = 0; k < n; k++) {
                /* a:b in a pattern names the module's a, bound as b */
                const char *local = it[k].b;
                for (int q = b; q < s; q++) if (ident(q) && !strcmp(tk[q].s, it[k].a) && is(q + 1, ":") && ident(q + 2)) local = tk[q + 2].s;
                add_bind(o, local, it[k].a, mod, type, 0); bound = 1;
            }
            for (int q = b; q < s; q++) mask[q] = 1;
        } else if (is(s, "=") && ident(s - 1) && (is(s - 2, "const") || is(s - 2, "let"))) {
            add_bind(o, tk[s - 1].s, "*", mod, type, 0); bound = 1;
            mask[s - 1] = 1;
        }
        int j = i + 4;
        while (is(j, ")")) j++;
        if (is(j, ".") && ident(j + 1) && !is(j + 1, "then")) {
            snprintf(chain, sizeof chain, "import(%.80s)", mod);
            int e = member_chain(j, chain, sizeof chain);
            add_use(mod, "*", chain, type ? U_TYPE : how_at(i, e), f, tl[i]);
        } else if (!bound) add_use(mod, "*", "(dynamic import, no binding followed)", type ? U_TYPE : U_REF, f, tl[i]);
    }
    for (int b = 0; b < o->nb; b++) {
        Bind *B = &o->b[b];
        int seen = 0, imported_line = 0;
        if (B->reexport) { add_use(B->mod, B->orig, B->orig, U_REEXPORT, f, B->line); continue; }
        imported_line = B->line;
        char *hidden = calloc((size_t)ntk + 1, 1);
        shadow_mask(B->local, hidden);
        for (int i = 0; i < ntk; i++) {
            if (!ident(i) || mask[i] || strcmp(tk[i].s, B->local)) continue;
            if (hidden[i]) { nshadowed += !is(i - 1, "."); continue; }
            if (is(i - 1, ".") && !(is(i - 2, ".") && is(i - 3, "."))) continue;
            if (is(i + 1, ":") && (is(i - 1, "{") || is(i - 1, ",") || is(i - 1, "("))) continue;
            if (is(i - 1, "function")) continue;
            if (is(i + 1, "(") && (is(i - 1, "{") || is(i - 1, "}") || is(i - 1, ",") || is(i - 1, ";") || is(i - 1, "async") || is(i - 1, "public") || is(i - 1, "private") || is(i - 1, "protected") || is(i - 1, "static"))) {
                int a = after_paren(i + 1);
                if (is(a, "{") || is(a, ":")) continue;
            }
            int whole = !strcmp(B->orig, "*") || !strcmp(B->orig, "default");
            snprintf(chain, sizeof chain, "%.80s", whole ? B->local : B->orig);
            int e = member_chain(i + 1, chain, sizeof chain);
            add_use(B->mod, B->orig, chain, B->type ? U_TYPE : how_at(i, e), f, tl[i]);
            seen = 1;
        }
        if (!seen) add_use(B->mod, B->orig, !strcmp(B->orig, "*") || !strcmp(B->orig, "default") ? B->local : B->orig, U_IMPORTED, f, imported_line);
    }
}
static int cmpuse(const void *a, const void *b) {
    const Use *x = a, *y = b;
    int r = strcmp(x->mod, y->mod);
    if (!r) r = strcmp(x->orig, y->orig);
    if (!r) r = strcmp(x->chain, y->chain);
    if (!r) r = strcmp(files[x->file].path, files[y->file].path);
    if (!r) r = x->line - y->line;
    if (!r) r = x->how - y->how;
    return r;
}
typedef struct { const char *mod, *orig, *chain; int files, calls, others; int how[U_N]; int first[3], nfirst, a, b; } Need;
static int cmpneed_calls(const void *a, const void *b) {
    const Need *x = a, *y = b;
    if (x->calls != y->calls) return y->calls - x->calls;
    if (x->files != y->files) return y->files - x->files;
    int r = strcmp(x->chain, y->chain);
    return r ? r : strcmp(x->orig, y->orig);
}
typedef struct { const char *mod, *verdict; int files, names, calls; } ModSum;
static int cmpmod(const void *a, const void *b) {
    const ModSum *x = a, *y = b;
    if (x->files != y->files) return y->files - x->files;
    if (x->calls != y->calls) return y->calls - x->calls;
    return strcmp(x->mod, y->mod);
}
static void write_needs(const char *out, const char *notes_tsv, FILE *md) {
    for (int f = 0; f < nfiles; f++) {
        if (!is_svc_row(f)) continue;
        load_tokens(f);
        free(impmask); impmask = calloc((size_t)ntk + 1, 1);
        Outside o; outside_of(&o);
        uses_of(f, &o, impmask);
    }
    qsort(uses, (size_t)nuses, sizeof *uses, cmpuse);
    Need *need = NULL; int nn = 0, cn = 0;
    for (int i = 0; i < nuses;) {
        int j = i;
        while (j < nuses && !strcmp(uses[j].mod, uses[i].mod) && !strcmp(uses[j].orig, uses[i].orig) && !strcmp(uses[j].chain, uses[i].chain)) j++;
        if (blocks_outside(map_of(uses[i].mod))) {
            GROW(need, nn, cn);
            Need *N = &need[nn++];
            memset(N, 0, sizeof *N);
            N->mod = uses[i].mod; N->orig = uses[i].orig; N->chain = uses[i].chain; N->a = i; N->b = j;
            int last = -1;
            for (int k = i; k < j; k++) {
                if (uses[k].file != last) { N->files++; last = uses[k].file; }
                N->how[uses[k].how]++;
                if (uses[k].how == U_CALL || uses[k].how == U_NEW) N->calls++;
                else if (uses[k].how != U_IMPORTED) N->others++;
                if (N->nfirst < 3) N->first[N->nfirst++] = k;
            }
        }
        i = j;
    }
    FILE *o = out_open(out, "replacement-needs.tsv");
    fprintf(o, "module\tverdict\timport\tused\tfiles\tcall_sites\tother_uses\tkinds\tuse1\tuse2\tuse3\n");
    for (int k = 0; k < nn; k++) {
        Need *N = &need[k];
        const Map *m = map_of(N->mod);
        fprintf(o, "%s\t%s\t%s\t%s\t%d\t%d\t%d\t", N->mod, m ? m->verdict : "UNASSIGNED", N->orig, N->chain, N->files, N->calls, N->others);
        int sep = 0;
        for (int h = 0; h < U_N; h++) if (N->how[h]) { fprintf(o, "%s%s %d", sep++ ? ", " : "", UNAME[h], N->how[h]); }
        for (int q = 0; q < 3; q++) {
            if (q < N->nfirst) { Use *u = &uses[N->first[q]]; fprintf(o, "\t%s:%d", files[u->file].path, u->line); }
            else fprintf(o, "\t");
        }
        fprintf(o, "\n");
    }
    fclose(o);
    /* per module */
    ModSum ms[128]; int nm = 0;
    for (int k = 0; k < nn;) {
        int j = k;
        while (j < nn && !strcmp(need[j].mod, need[k].mod)) j++;
        ModSum *M = &ms[nm++];
        memset(M, 0, sizeof *M);
        M->mod = need[k].mod; M->verdict = map_of(M->mod) ? map_of(M->mod)->verdict : "UNASSIGNED";
        Set fs = { 0 }, names = { 0 };
        for (int q = k; q < j; q++) {
            M->calls += need[q].calls;
            set_add(&names, need[q].orig, 1);
            for (int u = need[q].a; u < need[q].b; u++) set_add(&fs, files[uses[u].file].path, 1);
        }
        M->files = fs.n; M->names = names.n;
        k = j;
    }
    qsort(ms, (size_t)nm, sizeof *ms, cmpmod);
    static char *note_mod[64], *note_txt[64]; int nnote = 0;
    FILE *nf = fopen(notes_tsv, "r");
    if (nf) {
        static char line[4096]; char *c[2];
        while (fgets(line, sizeof line, nf) && nnote < 64) {
            cut_tabs(line, c, 2);
            if (*c[1]) { note_mod[nnote] = strdup(c[0]); note_txt[nnote++] = strdup(c[1]); }
        }
        fclose(nf);
    }
    fprintf(md, "\n## What the service files use of the modules with no full stand-in\n\n");
    fprintf(md, "Every name and member, with counts and the first three uses: lanes/t24/replacement-needs.tsv (%d rows, %d modules). All %s of crate zc-services are read, ported ones too. A call site is `x(..)` or `new X(..)`; other uses are references, types, extends and re-exports. Methods called on an OBJECT that a module returned are not followed. Rests on names (tokens), not on the TypeScript compiler.\n\n", nn, nm, "ledger files");
    fprintf(md, "| module | verdict | files | imported names (default and * count as one each) | call sites | most called (sites) | what the port lacks (run 4, by names) |\n|---|---|---|---|---|---|---|\n");
    for (int i = 0; i < nm; i++) {
        Need *t = NULL; int n = 0, c = 0;
        for (int k = 0; k < nn; k++) if (!strcmp(need[k].mod, ms[i].mod)) { GROW(t, n, c); t[n++] = need[k]; }
        qsort(t, (size_t)n, sizeof *t, cmpneed_calls);
        fprintf(md, "| %s | %s | %d | %d | %d | ", ms[i].mod, ms[i].verdict, ms[i].files, ms[i].names, ms[i].calls);
        int shown = 0;
        for (int k = 0; k < n && k < 8 && t[k].calls; k++) fprintf(md, "%s%s %d", shown++ ? ", " : "", t[k].chain, t[k].calls);
        if (!shown) fprintf(md, "none called (types or references only)");
        { const Map *m = map_of(ms[i].mod); fprintf(md, " | %s |\n", m ? m->missing : ""); }
        free(t);
    }
    fprintf(md, "\n### What the service does with the five most used (by files; one Read of at most 60 lines each, lanes/t24/tools/needs-notes.tsv)\n\n");
    for (int i = 0; i < nm && i < 5; i++) {
        const char *txt = "(not read yet)";
        for (int q = 0; q < nnote; q++) if (!strcmp(note_mod[q], ms[i].mod)) txt = note_txt[q];
        /* the file with most call sites of the module */
        Set cnt = { 0 };
        for (int u = 0; u < nuses; u++) if (!strcmp(uses[u].mod, ms[i].mod)) set_add(&cnt, files[uses[u].file].path, uses[u].how == U_CALL || uses[u].how == U_NEW);
        set_sort(&cnt);
        int best = 0;
        for (int q = 1; q < cnt.n; q++) if (cnt.e[q].n > cnt.e[best].n) best = q;
        int lo = 1 << 30, hi = 0;
        for (int u = 0; u < nuses; u++) if (!strcmp(uses[u].mod, ms[i].mod) && !strcmp(files[uses[u].file].path, cnt.e[best].s) && (uses[u].how == U_CALL || uses[u].how == U_NEW)) { if (uses[u].line < lo) lo = uses[u].line; if (uses[u].line > hi) hi = uses[u].line; }
        fprintf(md, "- %s (heaviest: %s, %d sites in lines %d to %d): %s\n", ms[i].mod, cnt.e[best].s, cnt.e[best].n, lo, hi, txt);
    }
    fprintf(md, "\nOccurrences of an imported name that a local parameter or declaration of the same name hides are not counted: %d (rule by tokens, not by the compiler).\n", nshadowed);
    printf("needs: %d rows, %d modules, %d uses, %d hidden by a local\n", nn, nm, nuses, nshadowed);
}

/* ---- the queue ---- */
typedef struct { char *key; int kind; int falone, fwith; long lalone, lwith; } Blk;
static int cmpblk(const void *a, const void *b) {
    const Blk *x = a, *y = b;
    long p = x->lalone + x->lwith, q = y->lalone + y->lwith;
    if (p != q) return p < q ? 1 : -1;
    if (x->lalone != y->lalone) return x->lalone < y->lalone ? 1 : -1;
    return strcmp(x->key, y->key);
}
static int cmpbig(const void *a, const void *b) {
    int x = *(const int *)a, y = *(const int *)b;
    if (files[x].lines != files[y].lines) return files[y].lines - files[x].lines;
    return strcmp(files[x].path, files[y].path);
}
static void list_field(FILE *o, Set *s) {
    set_sort(s);
    fprintf(o, "\t%d\t", s->n);
    for (int i = 0; i < s->n; i++) fprintf(o, "%s%s", i ? "; " : "", s->e[i].s);
}
static void write_queue(const char *out, const char *work, const char *notes_tsv) {
    int *q = calloc((size_t)nfiles, sizeof *q), n = 0, nsvc = 0, nported = 0;
    for (int f = 0; f < nfiles; f++) {
        if (!is_svc_row(f)) continue;
        nsvc++;
        if (!sf[f].in_svc || !pf[f].done) { fprintf(stderr, "no layer or no sheet for %s\n", files[f].path); exit(2); }
        if (strcmp(ledger_state(f), "skeleton")) nported++;
        else q[n++] = f;
    }
    qsort(q, (size_t)n, sizeof *q, cmpqueue);
    FILE *o = out_open(out, "PORT-QUEUE.tsv"), *dd = out_open(work, "dep-diff.tsv");
    fprintf(o, "pos\tid\tpath\trust_file\tlines\tfile_layer\timporters\tcomponent\tflag\tn_package\twaits_package\tn_other_crate\twaits_other_crate\tn_no_row\twaits_no_row\tn_outside\twaits_outside\tready\ttest_cases\texported_names\tfs\tnet\tchild\tdb\n");
    Blk *blk = NULL; int nb = 0, cb = 0;
    Blk *nor = NULL; int nr = 0, cr = 0;
    int *ready = calloc((size_t)n + 1, sizeof *ready), nready = 0;
    int ndiff = 0, ndiff_layer0 = 0, ndiff_ready = 0, layer0_waits = 0;
    long ban_n = 0, ban_l = 0, part_n = 0, part_l = 0;
    long total = 0, readyl = 0, lay_n[16] = { 0 }, lay_l[16] = { 0 }, lay_rn[16] = { 0 }, lay_rl[16] = { 0 };
    long kind_n[4] = { 0 }, kind_l[4] = { 0 };
    for (int p = 0; p < n; p++) {
        int f = q[p];
        Row *r = &rows[files[f].ledger];
        Set pk = { 0 }, ot = { 0 }, no = { 0 }, ex = { 0 };
        for (int k = 0; k < sf[f].n; k++) {
            int g = sf[f].dep[k];
            if (files[g].ledger < 0) { fprintf(stderr, "edge to a file with no row: %s\n", files[g].path); exit(2); }
            if (!strcmp(ledger_state(g), "skeleton")) set_add(&pk, files[g].path, 1);
        }
        int extra = 0;
        for (int k = 0; k < pf[f].D.n; k++) {
            int g = pf[f].D.d[k].file;
            if (g == f) continue;
            if (files[g].ledger < 0) set_add(&no, files[g].path, 1);
            else if (strcmp(ledger_state(g), "skeleton")) continue;
            else if (is_svc_row(g)) {
                int hit = 0;
                for (int j = 0; j < sf[f].n; j++) if (sf[f].dep[j] == g) hit = 1;
                if (!hit) { fprintf(dd, "%s\t%d\t%s\n", files[f].path, sf[f].layer, files[g].path); extra++; }
            } else set_add(&ot, files[g].path, 1);
        }
        Outside ob; load_tokens(f); free(impmask); impmask = calloc((size_t)ntk + 1, 1); outside_of(&ob);
        for (int k = 0; k < ob.n; k++) {
            const Map *m = map_of(ob.x[k].mod);
            if (!ob.x[k].type_only && blocks_outside(m)) set_add(&ex, ob.x[k].mod, 1);
        }
        int blockers = pk.n + ot.n + no.n + ex.n;
        if (extra) { ndiff++; if (!sf[f].layer) ndiff_layer0++; if (!blockers) ndiff_ready++; }
        if (!sf[f].layer && pk.n) layer0_waits++;
        int ok = !blockers, lines = files[f].lines, L = sf[f].layer;
        {
            int ban = 0, part = 0;
            for (int k = 0; k < no.n; k++) ban += path_banned(no.e[k].s) != 0;
            for (int k = 0; k < ex.n; k++) { const Map *m = map_of(ex.e[k].s); part += m && !strcmp(m->verdict, "PARTLY"); }
            if (blockers && !pk.n && !ot.n && !ex.n && ban == no.n) { ban_n++; ban_l += lines; }
            if (blockers && !pk.n && !ot.n && !no.n && part == ex.n) { part_n++; part_l += lines; }
        }
        total += lines; lay_n[L]++; lay_l[L] += lines;
        if (ok) { ready[nready++] = f; readyl += lines; lay_rn[L]++; lay_rl[L] += lines; }
        if (pk.n) { kind_n[0]++; kind_l[0] += lines; }
        if (ot.n) { kind_n[1]++; kind_l[1] += lines; }
        if (no.n) { kind_n[2]++; kind_l[2] += lines; }
        if (ex.n) { kind_n[3]++; kind_l[3] += lines; }
        char comp[1200] = "-";
        if (sf[f].comp_size > 1) snprintf(comp, sizeof comp, "PAIR, ported together: %s + %s", files[f].path, files[partner(f)].path);
        fprintf(o, "%d\t%s\t%s\t%s\t%d\t%d\t%d\t%s\t%s", p + 1, r->f[0], files[f].path, r->f[12], lines, L, sf[f].importers, comp, *r->f[2] ? r->f[2] : "-");
        list_field(o, &pk); list_field(o, &ot); list_field(o, &no); list_field(o, &ex);
        World *w = &pf[f].W;
        fprintf(o, "\t%s\t%d\t%d\t%d\t%d\t%d\t%d\n", ok ? "yes" : "no", pf[f].cases, pf[f].exports, w->n[W_FS], w->n[W_NET], w->n[W_PROC], w->n[W_DB]);
        /* what the file waits on, one by one */
        Set *S[3] = { &pk, &ot, &ex };
        for (int s = 0; s < 3; s++) for (int k = 0; k < S[s]->n; k++) {
            int i;
            for (i = 0; i < nb; i++) if (!strcmp(blk[i].key, S[s]->e[k].s)) break;
            if (i == nb) { GROW(blk, nb, cb); memset(&blk[nb], 0, sizeof *blk); blk[nb].key = S[s]->e[k].s; blk[nb++].kind = s; }
            if (blockers == 1) { blk[i].falone++; blk[i].lalone += lines; } else { blk[i].fwith++; blk[i].lwith += lines; }
        }
        for (int k = 0; k < no.n; k++) {
            int i;
            for (i = 0; i < nr; i++) if (!strcmp(nor[i].key, no.e[k].s)) break;
            if (i == nr) { GROW(nor, nr, cr); memset(&nor[nr], 0, sizeof *nor); nor[nr++].key = no.e[k].s; }
            if (blockers == 1) { nor[i].falone++; nor[i].lalone += lines; } else { nor[i].fwith++; nor[i].lwith += lines; }
        }
    }
    fclose(o); fclose(dd);
    if (nb) qsort(blk, (size_t)nb, sizeof *blk, cmpblk);
    if (nr) qsort(nor, (size_t)nr, sizeof *nor, cmpblk);

    FILE *md = out_open(out, "PORT-QUEUE.md");
    fprintf(md, "# The port queue of the services\n\nWritten by lanes/t24/tools/sheets5.c with queue.h (command in lanes/t24/STATUS.md). The queue: lanes/t24/PORT-QUEUE.tsv. Paths of the original are relative to its root. Skeleton or ported is read from the port at the time of the run.\n\n");
    fprintf(md, "- Ledger files of crate zc-services: %d; ported: %d; rows of the queue (skeletons): %d, %ld lines.\n", nsvc, nported, n, total);
    fprintf(md, "- Order: file layer (lanes/t25/service-files.tsv), then the number of package files that import the file (most first, lanes/t25/service-file-edges.tsv), then path.\n");
    fprintf(md, "- Waits on: (1) package files it imports that are skeletons, by the t25 edges, type imports count; (2) skeleton files of other crates and (3) files in no ledger row, by this tool's resolver (imports followed through re-exports to the file that declares the name); (4) outside modules with a VALUE import and verdict NONE FOUND or PARTLY (lanes/t24/replacements.tsv, verdicts by NAMES, run 4). PARTLY blocks here; in SHEETS.md and the sheets it does not.\n");
    fprintf(md, "- A PARTLY module blocks every importer, also one that takes only names the port already has: lanes/t24/replacement-needs.tsv says which names each takes.\n");
    fprintf(md, "- Check of (1): layer 0 files that wait on a package file: %d. The resolver finds a skeleton package file that the t25 edges do not list for %d rows (%d of layer 0, %d READY rows); they are in lanes/t24/work/dep-diff.tsv and are NOT counted in (1).\n\n", layer0_waits, ndiff, ndiff_layer0, ndiff_ready);
    fprintf(md, "| waits on | files | their lines |\n|---|---|---|\n");
    static const char *KN[4] = { "(1) a package skeleton", "(2) a skeleton of another crate", "(3) a file with no ledger row", "(4) a module NONE FOUND or PARTLY" };
    for (int k = 0; k < 4; k++) fprintf(md, "| %s | %ld | %ld |\n", KN[k], kind_n[k], kind_l[k]);
    fprintf(md, "\nNot READY, but the only waits are files banned by path (never ported: the porting lane needs a ruling on the import): %ld files, %ld lines. Not READY, but the only waits are PARTLY modules: %ld files, %ld lines.\n", ban_n, ban_l, part_n, part_l);
    fprintf(md, "\n(A file is in every row whose kind it waits on.)\n\n## READY today: %d files, %ld lines\n\n| file layer | skeletons | their lines | READY | READY lines |\n|---|---|---|---|---|\n", nready, readyl);
    for (int L = 0; L < 16; L++) if (lay_n[L]) fprintf(md, "| %d | %ld | %ld | %ld | %ld |\n", L, lay_n[L], lay_l[L], lay_rn[L], lay_rl[L]);
    if (nready) qsort(ready, (size_t)nready, sizeof *ready, cmpbig);
    fprintf(md, "\n### The %d largest READY files\n\n| file | lines | layer | importers | test cases |\n|---|---|---|---|---|\n", nready < 40 ? nready : 40);
    for (int i = 0; i < nready && i < 40; i++) fprintf(md, "| %s | %d | %d | %d | %d |\n", files[ready[i]].path, files[ready[i]].lines, sf[ready[i]].layer, sf[ready[i]].importers, pf[ready[i]].cases);
    fprintf(md, "\n## What unblocks the most lines: the ten first\n\nRanked by the lines of all files that wait on it DIRECTLY. ALONE: it is the only thing the file waits on, so porting or replacing it makes the file READY. Files behind those (indirect waits) are not added.\n\n| skeleton or module | kind | files alone | lines alone | files with others | lines with others | lines together |\n|---|---|---|---|---|---|---|\n");
    static const char *BK[3] = { "package skeleton", "other-crate skeleton", "module" };
    for (int i = 0; i < nb && i < 10; i++) fprintf(md, "| %s | %s | %d | %ld | %d | %ld | %ld |\n", blk[i].key, BK[blk[i].kind], blk[i].falone, blk[i].lalone, blk[i].fwith, blk[i].lwith, blk[i].lalone + blk[i].lwith);
    fprintf(md, "\n## Files with no ledger row that skeletons wait on (%d files)\n\n| file | banned by path | files alone | lines alone | files with others | lines with others | lines together |\n|---|---|---|---|---|---|---|\n", nr);
    for (int i = 0; i < nr; i++) fprintf(md, "| %s | %s | %d | %ld | %d | %ld | %ld |\n", nor[i].key, path_banned(nor[i].key) ? "yes" : "no", nor[i].falone, nor[i].lalone, nor[i].fwith, nor[i].lwith, nor[i].lalone + nor[i].lwith);
    write_needs(out, notes_tsv, md);
    fclose(md);
    printf("queue %d rows %ld lines; ported %d; ready %d files %ld lines; layer0 waits %d; dep diff rows %d (layer0 %d, ready %d); blockers %d; no-row files %d\n", n, total, nported, nready, readyl, layer0_waits, ndiff, ndiff_layer0, ndiff_ready, nb, nr);
}
